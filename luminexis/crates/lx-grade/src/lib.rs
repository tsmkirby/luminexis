//! Native display-referred OKLab grading v1.
pub use lx_par::threads as kernel_threads;
mod profile;
pub mod curve;
use profile::smoothstep;
pub use profile::{Crossovers, GradeV1, Handle};
pub const MODULE_VERSION: u32 = 1;
pub const FULL_RADIUS_CHROMA: f32 = 0.035;
const TO_LMS: [[f32; 3]; 3] = [
    [0.6167389255, 0.3601543979, 0.0230383550],
    [0.2651619013, 0.6358482354, 0.0990090098],
    [0.1001588437, 0.2040016768, 0.6961754436],
];
const TO_LAB: [[f32; 3]; 3] = [
    [0.2104542553, 0.7936177850, -0.0040720468],
    [1.9779984951, -2.4285922050, 0.4505937099],
    [0.0259040371, 0.7827717662, -0.8086757660],
];
const FROM_LAB: [[f32; 3]; 3] = [
    [0.9999999985, 0.3963377922, 0.2158037581],
    [1.0000000089, -0.1055613423, -0.0638541748],
    [1.0000000547, -0.0894841821, -1.2914855379],
];
const TO_REC: [[f32; 3]; 3] = [
    [2.1399652277, -1.2462539288, 0.1064230138],
    [-0.8848439323, 2.1632007850, -0.2783652035],
    [-0.0485894715, -0.4545883337, 1.5026783433],
];
const TO_SRGB: [[f32; 3]; 3] = [
    [4.0765379653, -3.3070961345, 0.2308224557],
    [-1.2686058017, 2.6097474109, -0.3411636310],
    [-0.0041975494, -0.7035684926, 1.7072056662],
];

pub fn commit(grade: &GradeV1) -> [[f32; 3]; 3] {
    grade.handles.map(|h| {
        let theta = f64::from(h.hue).to_radians();
        let r = h.radius.clamp(0.0, 1.0) * FULL_RADIUS_CHROMA;
        [r * theta.cos() as f32, r * theta.sin() as f32, h.luminance]
    })
}
fn transform(m: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}
// Correct the hardware/library cube-root estimate with a compensated Newton step.
fn cube_root(x: f32) -> f32 {
    if x == 0.0 { return x; }
    let r = x.abs().powf(1.0 / 3.0).copysign(x);
    let square = r * r;
    let error = (-r).mul_add(r, square);
    let residual = (-square).mul_add(r, x) + error * r;
    r + residual / (3.0 * square)
}

fn lab_lms(lab: [f32; 3]) -> [f32; 3] {
    transform(FROM_LAB, lab).map(|x| x * x * x)
}
fn in_gamut(lab: [f32; 3]) -> bool {
    transform(TO_SRGB, lab_lms(lab))
        .iter()
        .all(|&x| (0.0..=1.0).contains(&x))
}
/// Soft knee at 90% of the sRGB chroma boundary, constant L and hue.
fn compress(lab: [f32; 3]) -> [f32; 3] {
    let [l, a, b] = lab;
    let ray = |scale| [l, a * scale, b * scale];
    if in_gamut(ray(1.1111111)) {
        return lab;
    }
    let (mut low, mut high) = (0.0, 1.1111111);
    for _ in 0..20 {
        let middle = (low + high) * 0.5;
        if in_gamut(ray(middle)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    let knee = 0.9 * low;
    let span = 0.1 * low;
    let excess = 1.0 - knee;
    ray(knee + span * excess / (span + excess))
}
fn wheel_point(lab: [f32; 3]) -> [f32; 2] {
    let [_, chroma, hue] = lx_chroma::colour::lab_to_lch(lab);
    let theta = lx_chroma::wheel::oklab_to_wheel(f64::from(hue)).to_radians();
    [chroma * theta.cos() as f32, chroma * theta.sin() as f32]
}

fn grade_pixel(px: [f32; 4], grade: &GradeV1, offsets: &[[f32; 3]; 3]) -> [f32; 4] {
    let mut lab = transform(
        TO_LAB,
        transform(TO_LMS, [px[0], px[1], px[2]]).map(cube_root),
    );
    let l = lab[0];
    // Mask coordinate is the CIE L* nonlinearity of D65 luminance.
    let y = 0.2627002 * px[0] + 0.6779981 * px[1] + 0.0593017 * px[2];
    let tone = cube_root(y.max(0.0));
    let w = grade.crossovers.weights(tone);
    let delta: [f32; 3] =
        std::array::from_fn(|c| w[0] * offsets[0][c] + w[1] * offsets[1][c] + w[2] * offsets[2][c]);
    let fade = smoothstep(0.0, 0.15, l) * smoothstep(0.0, 0.15, 1.0 - l);
    if !(0.0..1.0).contains(&l) || delta == [0.0; 3] || fade == 0.0 {
        return px;
    }
    lab[0] = (l + delta[2] * fade).clamp(0.0, 1.0);
    if delta[0] != 0.0 || delta[1] != 0.0 {
        let [x, y] = wheel_point(lab);
        let x = x + delta[0] * fade;
        let y = y + delta[1] * fade;
        let chroma = x.hypot(y);
        let hue = lx_chroma::wheel::wheel_to_oklab(f64::from(y.atan2(x).to_degrees())).to_radians();
        lab[1] = chroma * hue.cos() as f32;
        lab[2] = chroma * hue.sin() as f32;
    }
    let compressed = compress(lab);
    // Fade the compression as well to preserve continuity near the endpoints
    // even when incoming display-linear Rec.2020 is outside sRGB.
    lab[1] += (compressed[1] - lab[1]) * fade;
    lab[2] += (compressed[2] - lab[2]) * fade;
    let [r, g, b] = transform(TO_REC, lab_lms(lab));
    [r, g, b, px[3]]
}

/// Finish an owned sharpened picture without allocating another full plane.
pub fn process_in_place(image: &mut [f32], grade: &GradeV1) {
    if grade.is_identity() { return; }
    let curve = (!grade.curve.is_identity()).then(|| grade.curve.bake());
    let offsets = commit(grade);
    lx_par::par_bands_mut(image, 4, 1024, |_, band| {
        if let Some(t) = &curve {
            let mut scratch = [0.; 4096];
            for strip in band.chunks_mut(4096) {
                let input = &mut scratch[..strip.len()];
                input.copy_from_slice(strip);
                t.strip(input, strip);
            }
        }
        if !grade.wheels_neutral() {
            for dst in band.chunks_exact_mut(4) {
                let px = grade_pixel((&*dst).try_into().unwrap(), grade, &offsets);
                dst.copy_from_slice(&px);
            }
        }
    });
}

pub fn process(input: &[f32], output: &mut [f32], grade: &GradeV1) {
    assert_eq!(input.len(), output.len());
    assert_eq!(input.len() % 4, 0);
    if grade.is_identity() {
        output.copy_from_slice(input);
        return;
    }
    let offsets = commit(grade);
    let curve = (!grade.curve.is_identity()).then(|| grade.curve.bake());
    lx_par::par_bands_mut(output, 4, 1024, |start, band| {
        if let Some(t) = &curve {
            t.strip(&input[start * 4..start * 4 + band.len()], band);
            if !grade.wheels_neutral() {
                for dst in band.chunks_exact_mut(4) {
                    let px = grade_pixel((&*dst).try_into().unwrap(), grade, &offsets);
                    dst.copy_from_slice(&px);
                }
            }
            return;
        }
        for (px, dst) in input[start * 4..start * 4 + band.len()]
            .chunks_exact(4)
            .zip(band.chunks_exact_mut(4))
        {
            dst.copy_from_slice(&grade_pixel(px.try_into().unwrap(), grade, &offsets));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_bits() {
        let input = [-0.0, -1.0, 2.0, f32::from_bits(0x7fc01234)];
        let mut out = [0.0; 4];
        process(&input, &mut out, &GradeV1::default());
        assert_eq!(input.map(f32::to_bits), out.map(f32::to_bits));
    }
    #[test]
    fn full_radius_matches_inverse_wheel_sum_and_radius_is_monotonic() {
        let before = [0.166375, 0.166375, 0.166375, 0.25];
        let baseline =
            lx_chroma::colour::linear_rec2020_to_oklab([before[0], before[1], before[2]]);
        for hue in (0..360).step_by(15) {
            let hue = hue as f32 + 7.5;
            let theta = f64::from(hue).to_radians();
            let mut previous = 0.0;
            for radius in [0.1, 0.25, 0.5, 0.75, 1.0] {
                let mut grade = GradeV1::default();
                grade.handles[1] = Handle {
                    hue,
                    radius,
                    luminance: 0.0,
                };
                let mut after = [0.0; 4];
                process(&before, &mut after, &grade);
                let lab =
                    lx_chroma::colour::linear_rec2020_to_oklab([after[0], after[1], after[2]]);
                let [x, y] = wheel_point(baseline);
                let x = x + FULL_RADIUS_CHROMA * radius * theta.cos() as f32;
                let y = y + FULL_RADIUS_CHROMA * radius * theta.sin() as f32;
                let expected_hue = lx_chroma::wheel::wheel_to_oklab(f64::from(y.atan2(x).to_degrees())).to_radians();
                let expected_chroma = x.hypot(y);
                let a = lab[1] - baseline[1];
                let b = lab[2] - baseline[2];
                let magnitude = a.hypot(b);
                assert!(magnitude > previous);
                assert!((lab[1] - expected_chroma * expected_hue.cos() as f32).abs() < 3e-6, "hue {hue} radius {radius} a {a} b {b}");
                assert!((lab[2] - expected_chroma * expected_hue.sin() as f32).abs() < 3e-6);
                assert_eq!(after[3].to_bits(), before[3].to_bits());
                previous = magnitude;
            }
        }
    }

    #[test]
    fn colored_pixel_moves_in_wheel_plane() {
        let hue = lx_chroma::wheel::wheel_to_oklab(180.0).to_radians();
        let rgb = transform(TO_REC, lab_lms([0.55, 0.05 * hue.cos() as f32, 0.05 * hue.sin() as f32]));
        let before = [rgb[0], rgb[1], rgb[2], 1.0];
        let mut grade = GradeV1::default();
        grade.handles[1] = Handle { hue: 90.0, radius: 1.0, luminance: 0.0 };
        let mut after = [0.0; 4];
        process(&before, &mut after, &grade);
        let point = |p: [f32; 4]| wheel_point(lx_chroma::colour::linear_rec2020_to_oklab([p[0], p[1], p[2]]));
        let base = point(before);
        let target = point(after);
        assert!((target[0] - base[0]).abs() < 3e-6);
        assert!((target[1] - base[1] - FULL_RADIUS_CHROMA).abs() < 3e-6);
    }

    #[test]
    fn near_white_endpoint_is_continuous() {
        let input = [1.095742, 1.0508406, 0.22822404, 0.0];
        let mut grade = GradeV1::default();
        grade.handles[2] = Handle {
            hue: 30.0,
            radius: 0.5,
            luminance: 0.0,
        };
        let mut output = [0.0; 4];
        process(&input, &mut output, &grade);
        for (a, b) in input.into_iter().zip(output) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn gamut_knee_keeps_lightness_and_hue() {
        let lab = [0.6, 0.4, -0.2];
        let compressed = compress(lab);
        assert_eq!(lab[0], compressed[0]);
        assert!((lab[1] * compressed[2] - lab[2] * compressed[1]).abs() < 1e-6);
        assert!(compressed[1].abs() < lab[1].abs());
        assert!(in_gamut(compressed));
    }

    #[test]
    fn cie_lightness_crossovers() {
        let crossovers = Crossovers::default();
        for (lightness, expected) in [
            (32.0, [1.0, 0.0, 0.0]),
            (35.0, [0.5, 0.5, 0.0]),
            (38.0, [0.0, 1.0, 0.0]),
            (67.0, [0.0, 1.0, 0.0]),
            (70.0, [0.0, 0.5, 0.5]),
            (73.0, [0.0, 0.0, 1.0]),
        ] {
            let tone: f32 = (lightness + 16.0) / 116.0;
            let y = tone * tone * tone;
            for (actual, expected) in crossovers.weights(cube_root(y)).into_iter().zip(expected) {
                assert!((actual - expected).abs() < 3e-6);
            }
        }
    }

    #[test]
    fn partition() {
        for i in 0..=1000 {
            let w = Crossovers::default().weights(i as f32 / 1000.0);
            assert!(w.iter().all(|&x| x >= 0.0 && x <= 1.0));
            assert!((w.iter().sum::<f32>() - 1.0).abs() <= f32::EPSILON);
        }
    }
}

/// Darktable negotiates D50 Lab at colorout. Reconstruct the linear Rec.2020
/// working values using its pinned work-profile matrices, grade them, then
/// return Lab to colorout for the original output transform.
pub fn process_colorout_lab(input: &[f32], output: &mut [f32], grade: &GradeV1) {
    assert_eq!(input.len(), output.len());
    assert_eq!(input.len() % 4, 0);
    if grade.is_identity() {
        output.copy_from_slice(input);
        return;
    }
    // The same LCMS Rec.2020 colourants and inverse as the exact port's
    // WorkProfile::linear_rec2020 (stored as f32 bit patterns).
    let to_xyz = [
        [0x3f2c68d8, 0x3e29a6d4, 0x3e000d09],
        [0x3e8ede67, 0x3f2ce390, 0x3d3ad3c1],
        [0xbafd52fa, 0x3cf59ba4, 0x3f4bfe72],
    ]
    .map(|row| row.map(f32::from_bits));
    let to_rgb = [
        [0x3fd2d919, 0xbec98954, 0xbe71a27b],
        [0xbf2ebff7, 0x3fd2e4df, 0x3c51edd2],
        [0x3cf320b1, 0xbd80e9c0, 0x3fa07f4d],
    ]
    .map(|row| row.map(f32::from_bits));
    let offsets = commit(grade);
    let curve = (!grade.curve.is_identity()).then(|| grade.curve.bake());
    lx_par::par_bands_mut(output, 4, 1024, |start, band| {
        for (lab, dst) in input[start * 4..start * 4 + band.len()]
            .chunks_exact(4)
            .zip(band.chunks_exact_mut(4))
        {
            let y = (lab[0] + 16.0) / 116.0;
            let f = [y + lab[1] / 500.0, y, y - lab[2] / 200.0];
            let xyz = std::array::from_fn(|i| {
                let v = f[i];
                let linear = if v > 6.0 / 29.0 {
                    v * v * v
                } else {
                    (116.0 * v - 16.0) / (24389.0 / 27.0)
                };
                linear * [0.9642, 1.0, 0.8249][i]
            });
            let [r, g, b] = transform(to_rgb, xyz);
            let before = [r, g, b, lab[3]];
            let curved = curve.as_ref().map_or(before, |t| t.pixel(before));
            let after = if grade.wheels_neutral() { curved } else { grade_pixel(curved, grade, &offsets) };
            if before.map(f32::to_bits) == after.map(f32::to_bits) {
                dst.copy_from_slice(lab);
                continue;
            }
            let xyz = transform(to_xyz, [after[0], after[1], after[2]]);
            let [x, y, z] = std::array::from_fn(|i| {
                let v = xyz[i] / [0.9642, 1.0, 0.8249][i];
                if v > 216.0 / 24389.0 {
                    v.cbrt()
                } else {
                    ((24389.0 / 27.0) * v + 16.0) / 116.0
                }
            });
            dst.copy_from_slice(&[116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z), lab[3]]);
        }
    });
}
