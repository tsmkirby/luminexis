//! Absolute error and OKLab ΔE after the display transform.
//!
//! ΔE is the Euclidean distance in OKLab between the two displayed pixels,
//! times 100 (the same scale as `docs/SOURCING.md`'s GreyCard comparison).
//! Both images go through [`super::display_ref::encode_rgba8`] first, so the
//! figure is the error a viewer would see, including the TRC quantisation.
//! For a display-twin comparison the bytes are already that encode.

use super::display_ref::{encode_rgba8, EncodeLut};
use lx_chroma::colour::{linear_srgb_to_xyz, srgb_decode, xyz_to_oklab};

#[derive(Clone, Debug)]
pub struct ErrorStats {
    /// Max |reference − twin| on the module output (f32 lanes, or u8 codes).
    pub max_abs: f32,
    /// Nearest-rank p99.9 of those absolute errors.
    pub p999: f32,
    /// Max OKLab ΔE × 100 after the display transform.
    pub de_max_x100: f32,
    /// Nearest-rank p99.9 of the per-pixel OKLab ΔE × 100.
    pub de_p999_x100: f32,
    /// Display pixels at or above the strict Oklab x100 limit.
    pub de_ge_half: usize,
    pub worst: usize,
    pub n_lanes: usize,
}

impl ErrorStats {
    pub fn log(&self, label: &str) {
        eprintln!(
            "[lx-pipe gpu] {label} max_abs={:.6e} p99.9={:.6e} dE_max_x100={:.6e} dE_p99.9_x100={:.6e} pixels_ge_0.5={} worst_lane={} n={}",
            self.max_abs, self.p999, self.de_max_x100, self.de_p999_x100, self.de_ge_half, self.worst, self.n_lanes
        );
    }
}

/// Compare two packed RGBA f32 module outputs. ΔE is taken after the CPU display encode.
pub fn compare_linear(reference: &[f32], twin: &[f32]) -> ErrorStats {
    let n = reference.len().min(twin.len());
    let mut abs = Vec::with_capacity(n);
    let (mut max_abs, mut worst) = (0.0_f32, 0_usize);
    for i in 0..n {
        let err = abs_diff(reference[i], twin[i]);
        if err > max_abs {
            max_abs = err;
            worst = i;
        }
        abs.push(err);
    }
    let p999 = percentile_999(&mut abs);
    let lut = EncodeLut::new();
    let pixels = n / 4;
    let mut cpu = vec![0u8; pixels * 4];
    let mut gpu = vec![0u8; pixels * 4];
    encode_rgba8(&reference[..pixels * 4], &lut, &mut cpu);
    encode_rgba8(&twin[..pixels * 4], &lut, &mut gpu);
    let (de_max_x100, de_p999_x100, de_ge_half) = delta_e_displayed(&cpu, &gpu);
    ErrorStats { max_abs, p999, de_max_x100, de_p999_x100, de_ge_half, worst, n_lanes: n }
}

/// Compare two display encodes (RGBA8). `max_abs` is in code values.
pub fn compare_display(reference: &[u8], twin: &[u8]) -> ErrorStats {
    let n = reference.len().min(twin.len());
    let mut abs = Vec::with_capacity(n);
    let (mut max_abs, mut worst) = (0.0_f32, 0_usize);
    for i in 0..n {
        let err = (i32::from(reference[i]) - i32::from(twin[i])).unsigned_abs() as f32;
        if err > max_abs {
            max_abs = err;
            worst = i;
        }
        abs.push(err);
    }
    let p999 = percentile_999(&mut abs);
    let (de_max_x100, de_p999_x100, de_ge_half) = delta_e_displayed(&reference[..n], &twin[..n]);
    ErrorStats { max_abs, p999, de_max_x100, de_p999_x100, de_ge_half, worst, n_lanes: n }
}

fn abs_diff(a: f32, b: f32) -> f32 {
    if a.to_bits() == b.to_bits() {
        return 0.0;
    }
    let d = (a - b).abs();
    if d.is_finite() { d } else { f32::MAX / 4.0 }
}

/// `ceil(0.999 * n) - 1`, the nearest-rank index.
fn percentile_999(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let n = values.len();
    let rank = ((0.999 * n as f64).ceil() as usize).saturating_sub(1).min(n - 1);
    values.select_nth_unstable_by(rank, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[rank]
}

fn delta_e_displayed(reference: &[u8], twin: &[u8]) -> (f32, f32, usize) {
    let pixels = reference.len().min(twin.len()) / 4;
    let mut count = 0;
    let mut de = Vec::with_capacity(pixels);
    let mut max = 0.0_f32;
    for i in 0..pixels {
        let a = oklab_of_code(&reference[i * 4..i * 4 + 3]);
        let b = oklab_of_code(&twin[i * 4..i * 4 + 3]);
        let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() * 100.0;
        if d > max {
            max = d;
        }
        count += usize::from(d >= 0.5);
        de.push(d);
    }
    (max, percentile_999(&mut de), count)
}

fn oklab_of_code(rgb: &[u8]) -> [f32; 3] {
    let lin = [
        srgb_decode(f32::from(rgb[0]) / 255.0),
        srgb_decode(f32::from(rgb[1]) / 255.0),
        srgb_decode(f32::from(rgb[2]) / 255.0),
    ];
    xyz_to_oklab(linear_srgb_to_xyz(lin))
}

#[test]
fn displayed_outliers_are_counted_in_scaled_units() {
    let black = vec![0u8; 4 * 2000];
    let mut one_white = black.clone();
    one_white[..3].fill(255);
    let stats = compare_display(&black, &one_white);
    assert!(stats.de_max_x100 > 99.0);
    assert_eq!(stats.de_p999_x100, 0.0);
    assert_eq!(stats.de_ge_half, 1);
}
