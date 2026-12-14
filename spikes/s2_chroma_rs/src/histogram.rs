use crate::{colour::xyz_to_oklab, wheel::Wheel};

const STEP: f32 = 0.01;
const FOLD_WINDOW: f32 = 0.03;

/// ChromaScope's area reduction for an H×W×3 linear-XYZ probe.
pub fn downsample_xyz(xyz: &[[f32; 3]], height: usize, width: usize) -> Vec<[f32; 3]> {
    assert_eq!(xyz.len(), height * width);
    let pixels = height * width;
    if pixels <= 1_000_000 { return xyz.to_vec(); }
    let mut factor = ((pixels as f64 / 1_000_000.0).sqrt().ceil() as usize).max(1);
    while height.div_ceil(factor) * width.div_ceil(factor) > 1_000_000 { factor += 1; }
    let mut out = Vec::with_capacity(height.div_ceil(factor) * width.div_ceil(factor));
    for y0 in (0..height).step_by(factor) {
        let y1 = (y0 + factor).min(height);
        for x0 in (0..width).step_by(factor) {
            let x1 = (x0 + factor).min(width);
            let mut column_sums = vec![[0.0f32; 3]; x1-x0];
            for y in y0..y1 { for x in x0..x1 {
                let p = xyz[y * width + x];
                for c in 0..3 { column_sums[x-x0][c] += p[c]; }
            }}
            let mut sum = [0.0f32; 3];
            for col in column_sums { for c in 0..3 { sum[c] += col[c]; } }
            let n = ((y1-y0)*(x1-x0)) as f32;
            out.push(sum.map(|v| v/n));
        }
    }
    out
}

fn wheel_lut(wheel: &Wheel) -> Vec<f32> {
    let mut out = Vec::with_capacity(36_001);
    let mut prev = 0.0f64;
    for i in 0..=36_000 {
        let mut value = wheel.oklab_to_wheel(i as f64 * 0.01);
        if i > 0 {
            while value < prev - 180.0 { value += 360.0; }
            while value > prev + 180.0 { value -= 360.0; }
        }
        prev = value;
        out.push(value as f32);
    }
    out
}

fn interpolate(h: f32, table: &[f32], wheel: &Wheel, fold: f32) -> f64 {
    let position = h * (1.0f32 / STEP);
    let index = (position as i32).clamp(0, table.len() as i32 - 2) as usize;
    // NumPy 2 promotes float32 position - int32 index to float64 here.
    let frac = position as f64 - index as f64;
    let mut value = table[index] as f64 * (1.0 - frac) + table[index + 1] as f64 * frac;
    if (h - fold).abs() <= FOLD_WINDOW {
        value = (wheel.oklab_to_wheel(h as f64) as f32) as f64;
    }
    value
}

fn chromatic_bins(a: f32, b: f32, chroma: f32, table: &[f32], wheel: &Wheel, fold: f32) -> Option<(usize, f64)> {
    if chroma < 0.03 { return None; }
    // NumPy performs atan2 and degrees in float32 for these float32 arrays.
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    let mapped = interpolate(hue, table, wheel, fold).rem_euclid(360.0);
    Some((mapped.floor() as usize, chroma as f64))
}

fn finish_histogram(samples: impl Iterator<Item = (usize, f64)>) -> [f64; 360] {
    let mut hist = [0.0; 360];
    for (bin, weight) in samples { hist[bin] += weight; }
    let total: f64 = hist.iter().sum();
    if total > 0.0 { hist.iter_mut().for_each(|x| *x /= total); }
    hist
}

pub fn normalized_wheel(xyz: &[[f32; 3]], wheel: &Wheel) -> [f64; 360] {
    let table = wheel_lut(wheel);
    let fold = wheel.blue_envelope_oklab() as f32;
    finish_histogram(xyz.iter().filter_map(|p| {
        let lab = xyz_to_oklab(*p);
        chromatic_bins(lab[1], lab[2], lab[1].hypot(lab[2]), &table, wheel, fold)
    }))
}
