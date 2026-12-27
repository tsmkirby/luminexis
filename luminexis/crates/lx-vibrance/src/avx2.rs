//! Eight pixels at a time: the steps of `Controls::pixel` in the same order.

use crate::{Controls, FROM_WIDE, LUMA, TO_WIDE};
use lx_vmath::lanes::{each3, f, load, max, min, pick, store, F, LANES};

/// Change the leading whole groups of eight pixels and return how many floats
/// they take. The caller has checked [`lx_vmath::available`].
#[target_feature(enable = "avx2,fma")]
pub(crate) fn apply(controls: &Controls, rgba: &mut [f32]) -> usize {
    let (groups, _) = rgba.as_chunks_mut::<{ LANES * 4 }>();
    for group in groups.iter_mut() {
        let [r, g, b, a] = load(group);
        let [r, g, b] = pixel(controls, [r, g, b]);
        store([r, g, b, a], group);
    }
    groups.len() * LANES * 4
}

#[inline(always)]
fn multiply(m: &[[f32; 3]; 3], v: [F; 3]) -> [F; 3] {
    each3!(i => m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

#[inline(always)]
fn luma(p: [F; 3]) -> F {
    LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2]
}

#[inline(always)]
fn pixel(controls: &Controls, rgb: [F; 3]) -> [F; 3] {
    let zero = f(0.0);
    let mut wide = multiply(&TO_WIDE, rgb);
    let y = luma(wide);
    let valid = y.gt(zero).and(y.le(f(f32::MAX)));
    if controls.vibrance != 0.0 {
        let lowest = min(min(rgb[0], rgb[1]), rgb[2]);
        let gain = vibrance_gain(wide, (y - lowest) / y, controls.vibrance);
        wide = each3!(v in wide => y + gain * (v - y));
    }
    if controls.saturation != 0.0 {
        wide = saturate(wide, controls.saturation);
    }
    let out = multiply(&FROM_WIDE, wide);
    each3!(c => pick(valid, max(out[c], zero), rgb[c]))
}

#[inline(always)]
fn saturate(pixel: [F; 3], amount: f32) -> [F; 3] {
    let zero = f(0.0);
    let inside = each3!(v in pixel => max(v, zero));
    let y = luma(inside);
    let peak = max(max(max(inside[0], inside[1]), inside[2]), f(1.0));
    each3!(c => {
        let limit = peak * (1.0 - LUMA[c]);
        let moved = max(y + min(max((1.0 + amount) * (inside[c] - y), -limit), limit), zero);
        moved + (pixel[c] - inside[c]) * (1.0 + amount.min(0.0))
    })
}

#[inline(always)]
fn vibrance_gain(wide: [F; 3], fullness: F, amount: f32) -> F {
    let zero = f(0.0);
    let p = each3!(v in wide => max(v, zero));
    let value = max(max(p[0], p[1]), p[2]);
    let spread = value - min(min(p[0], p[1]), p[2]);
    let saturation = pick(value.gt(zero), spread / value, zero);
    if amount < 0.0 {
        let keep = (1.0 + 0.95 * amount).max(0.0).ln();
        return ((1.244 - 0.423 * saturation) * keep).exp();
    }
    let pale = 1.0 - saturation;
    let room = 1.4 * pale * (0.45 + 0.55 * pale);
    let gain = 1.0 + amount * room * brightness_weight(value) * skin_weight(p, value, spread);
    roll_off(fullness, gain)
}

#[inline(always)]
fn brightness_weight(value: F) -> F {
    let dark = value * value / (value * value + 0.0004);
    let bright = value / 0.6;
    dark / (0.896 * (1.0 + bright * bright.sqrt()))
}

#[inline(always)]
fn skin_weight([r, g, b]: [F; 3], value: F, spread: F) -> F {
    let zero = f(0.0);
    let last = 4.0 + (r - g) / spread;
    let last = pick(last.gt(f(3.0)), last - 6.0, last);
    let hue = 60.0 * pick(r.ge(value), (g - b) / spread, pick(g.ge(value), 2.0 + (b - r) / spread, last));
    let away = smoothstep(pick(hue.ge(zero), (hue - 30.0) / 20.0, -hue / 55.0));
    pick(spread.gt(zero), 0.27 + 0.73 * away, f(1.0))
}

#[inline(always)]
fn smoothstep(x: F) -> F {
    let t = min(max(x, f(0.0)), f(1.0));
    t * t * (3.0 - 2.0 * t)
}

#[inline(always)]
fn roll_off(fullness: F, gain: F) -> F {
    let knee = max(fullness, f(0.85));
    let target = fullness * gain;
    let room = 1.0 - knee;
    // Not `target > knee`: a NaN takes the same side as in the scalar code.
    let under = target.le(knee);
    if under.all() {
        return gain;
    }
    let bend = room.ge(f(1.0e-6)).without(under);
    let bent = pick(bend, -(target - knee) / room, f(0.0)).exp();
    pick(under, gain, pick(bend, (knee + room * (1.0 - bent)) / fullness, f(1.0)))
}
