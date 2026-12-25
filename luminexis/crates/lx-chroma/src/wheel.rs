//! Standard wheel mapping, including the monotone envelope at the blue fold.

use std::sync::LazyLock;

use crate::colour::{hue_deg, wheel_srgb_to_oklab};

const STEP: f64 = 0.25;
const KNOTS: usize = 1440;
const PROBE_STEPS: usize = 36_000;
const FOLD_WINDOW: f32 = 0.03;

static WHEEL: LazyLock<Wheel> = LazyLock::new(Wheel::build);

static PROBE_LUT: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let mut previous = 0.0;
    let mut turns = 0.0;
    (0..=PROBE_STEPS).map(|i| {
        let this = oklab_to_wheel(i as f64 * 0.01);
        let delta = this - previous;
        if i > 0 && delta < -180.0 {
            turns += 360.0;
        } else if i > 0 && delta > 180.0 {
            turns -= 360.0;
        }
        previous = this;
        (this + turns) as f32
    }).collect()
});

struct Wheel {
    ok: [f64; KNOTS],
    fold: f32,
}

impl Wheel {
    fn build() -> Self {
        use std::f32::consts::{PI, TAU};

        let mut previous = 0.0_f32;
        let mut correction = 0.0_f32;
        let mut envelope = f32::NEG_INFINITY;
        let ok: [f64; KNOTS] = std::array::from_fn(|i| {
            let [_, a, b] = wheel_srgb_to_oklab(saturated_srgb(i as f64 * STEP));
            let radians = hue_deg(a, b) * (PI / 180.0_f32);
            let delta = radians - previous;
            if i > 0 && delta.abs() >= PI {
                let phase = (delta + PI).rem_euclid(TAU) - PI;
                let phase = if phase == -PI && delta > 0.0 { PI } else { phase };
                correction += phase - delta;
            }
            previous = radians;
            envelope = envelope.max((radians + correction) * (180.0_f32 / PI));
            // Apply the ramp after promotion so the blue fold is invertible.
            f64::from(envelope) + i as f64 * 1e-9
        });
        let flat: Vec<_> = ok.windows(2).enumerate()
            .filter_map(|(i, pair)| (pair[1] - pair[0] < 1e-6).then_some(i))
            .collect();
        let fold = flat.get(flat.len() / 2).map_or(f32::NAN, |&i| ok[i] as f32);
        debug_assert!(ok.windows(2).all(|pair| pair[0] < pair[1]));
        Self { ok, fold }
    }
}

/// Where the video vectorscope's skin tone line (123 degrees, the line
/// [`crate::harmony::skin_check`] measures against) falls on the standard wheel.
/// Skin tones from light to dark spread about 10 degrees to either side.
pub const SKIN_LINE: f64 = 32.0;

pub(crate) fn saturated_srgb(wheel: f64) -> [f32; 3] {
    let hue = (wheel / 360.0) * 6.0;
    let sector = hue as usize;
    let fraction = hue - sector as f64;
    let q = 1.0 - fraction;
    let t = 1.0 - q;
    let rgb = match sector % 6 {
        0 => [1.0, t, 0.0],
        1 => [q, 1.0, 0.0],
        2 => [0.0, 1.0, t],
        3 => [0.0, q, 1.0],
        4 => [t, 0.0, 1.0],
        _ => [1.0, 0.0, q],
    };
    rgb.map(|v| v as f32)
}

fn interpolate(x: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> f64 {
    y0 + ((y1 - y0) / (x1 - x0)) * (x - x0)
}

/// Measure on the standard wheel, with red at zero and blue at 240 degrees.
pub fn oklab_to_wheel(hue: f64) -> f64 {
    let ok = &WHEEL.ok;
    let first = ok[0];
    let h = first + (hue - first).rem_euclid(360.0);
    let next = ok.partition_point(|&v| v <= h);
    if next == 0 {
        return f64::NAN;
    }
    let lo = (next - 1) as f64 * STEP;
    let hi = next as f64 * STEP;
    let upper = if next == KNOTS { first + 360.0 } else { ok[next] };
    interpolate(h, ok[next - 1], upper, lo, hi).rem_euclid(360.0)
}

/// Original float32 knot values, before the 1e-9 degree per-knot fold ramp.
pub fn wheel_knot_bases() -> [f32; KNOTS] {
    std::array::from_fn(|i| (WHEEL.ok[i] - i as f64 * 1e-9) as f32)
}

pub fn wheel_to_oklab(wheel: f64) -> f64 {
    let ok = &WHEEL.ok;
    let w = wheel.rem_euclid(360.0);
    let bin = ((w / STEP) as usize).min(KNOTS - 1);
    let upper = if bin + 1 == KNOTS { ok[0] + 360.0 } else { ok[bin + 1] };
    interpolate(w, bin as f64 * STEP, (bin + 1) as f64 * STEP, ok[bin], upper).rem_euclid(360.0)
}

pub(crate) fn probe_wheel(hue: f32) -> f64 {
    if (hue - WHEEL.fold).abs() <= FOLD_WINDOW {
        return f64::from(oklab_to_wheel(f64::from(hue)) as f32);
    }
    let position = hue * 100.0_f32;
    let index = (position as usize).min(PROBE_STEPS - 1);
    // NumPy promotes the float32 position minus the int32 index to float64.
    let fraction = f64::from(position) - index as f64;
    let lut = &*PROBE_LUT;
    let wheel = f64::from(lut[index]) * (1.0 - fraction) + f64::from(lut[index + 1]) * fraction;
    wheel.rem_euclid(360.0)
}

pub fn wheel_name(wheel: f64) -> &'static str {
    let w = wheel.rem_euclid(360.0);
    [
        (15.0, "red"), (40.0, "orange"), (52.0, "amber"), (70.0, "yellow"),
        (95.0, "yellow-green"), (145.0, "green"), (165.0, "green-cyan"),
        (195.0, "cyan"), (215.0, "azure"), (255.0, "blue"), (280.0, "violet"),
        (320.0, "magenta"), (345.0, "pink"),
    ].into_iter().find_map(|(edge, name)| (w < edge).then_some(name)).unwrap_or("red")
}

/// Signed smallest difference a - b in degrees, in (-180, 180].
pub fn ang_diff(a: f64, b: f64) -> f64 {
    let diff = (a - b + 180.0).rem_euclid(360.0) - 180.0;
    if diff == -180.0 { 180.0 } else { diff }
}

#[cfg(test)]
mod skin_line {
    use super::*;

    fn on_wheel(rgb: [f64; 3]) -> f64 {
        let [_, a, b] = wheel_srgb_to_oklab(rgb.map(|v| v as f32));
        oklab_to_wheel(f64::from(hue_deg(a, b)))
    }

    #[test]
    fn is_the_vectorscope_skin_line() {
        let (sin, cos) = 123.0_f64.to_radians().sin_cos();
        for y in [0.3, 0.4, 0.5, 0.6, 0.7, 0.8] {
            for amount in [0.03, 0.06, 0.10] {
                let (r, b) = (y + sin * amount / 0.877, y + cos * amount / 0.492);
                let hue = on_wheel([r, (y - 0.299 * r - 0.114 * b) / 0.587, b]);
                assert!((hue - SKIN_LINE).abs() < 1.0, "luma {y}, amount {amount}: {hue}");
            }
        }
    }

    /// ColorChecker dark and light skin, and Monk skin tones 5 to 10.
    #[test]
    fn real_skin_tones_fall_near_it() {
        for rgb in [0x735244, 0xc29682, 0xd7bd96, 0xa07e56, 0x825c43, 0x604134, 0x3a312a, 0x292420] {
            let hue = on_wheel([16, 8, 0].map(|s| f64::from(rgb >> s & 255) / 255.0));
            assert!((hue - SKIN_LINE).abs() < 11.0, "{rgb:06x}: {hue}");
        }
    }
}
