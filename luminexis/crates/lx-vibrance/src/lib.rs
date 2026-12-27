//! Vibrance and Saturation (P8-33). Our own operator, not a darktable port:
//! see `docs/design/overlap/vibrance-saturation.md` for how it was chosen.
//!
//! Both work on scene-linear Rec.2020 (D50 connection space), just before the
//! tone mapper, and move a colour along the line between itself and the grey
//! of its own luminance.
//!
//! * Saturation scales that distance by the same factor for every colour. At
//!   -100 the picture is monochrome, at +100 the distance is doubled.
//! * Vibrance moves pale colours more than rich ones. A positive amount spares
//!   skin and favours dark and middle tones over bright ones. A negative amount
//!   treats every hue and every brightness alike.
//!
//! The GPU twin is `chroma_controls` in `lx-pipe/src/gpu/colorbalance.wgsl`.

#[cfg(target_arch = "x86_64")]
mod avx2;

/// Linear Rec.2020 to linear ProPhoto RGB, and back. Every row adds up to one,
/// so a grey stays a grey.
const TO_WIDE: [[f32; 3]; 3] = [
    [0.835_242_1, 0.048_834_067, 0.115_923_86],
    [0.054_026_29, 0.928_921_6, 0.017_052_118],
    [-0.002_342_962_4, 0.036_345_545, 0.965_997_4],
];
const FROM_WIDE: [[f32; 3]; 3] = [
    [1.200_576_8, -0.057_517_76, -0.143_059_07],
    [-0.069_927_57, 1.080_611_2, -0.010_683_711],
    [0.005_542_936_3, -0.040_797_386, 1.035_254_5],
];
/// Luminance of ProPhoto RGB.
const LUMA: [f32; 3] = [0.288_037_04, 0.711_877_3, 0.000_085_632_72];

/// The two sliders, each from -1 to 1. Zero is off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub vibrance: f32,
    pub saturation: f32,
}

impl Controls {
    pub fn is_identity(&self) -> bool {
        self.vibrance == 0.0 && self.saturation == 0.0
    }

    /// Change RGBA pixels in place. Alpha is kept.
    pub fn apply(&self, rgba: &mut [f32]) {
        if self.is_identity() {
            return;
        }
        #[cfg(target_arch = "x86_64")]
        let rgba = if lx_vmath::available() {
            // SAFETY: the processor has AVX2 and FMA.
            let done = unsafe { avx2::apply(self, rgba) };
            &mut rgba[done..]
        } else {
            rgba
        };
        self.apply_scalar(rgba);
    }

    fn apply_scalar(&self, rgba: &mut [f32]) {
        for pixel in rgba.chunks_exact_mut(4) {
            let out = self.pixel([pixel[0], pixel[1], pixel[2]]);
            pixel[..3].copy_from_slice(&out);
        }
    }

    /// [`Self::apply`] on all cores.
    pub fn apply_parallel(&self, rgba: &mut [f32]) {
        if !self.is_identity() {
            lx_par::par_bands_mut(rgba, 4, 1_024, |_, band| self.apply(band));
        }
    }

    pub fn pixel(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut wide = multiply(&TO_WIDE, rgb);
        let y = luma(wide);
        // Black, or a pixel that is not a number: nothing to scale.
        if !(y > 0.0) || !y.is_finite() {
            return rgb;
        }
        if self.vibrance != 0.0 {
            // The way to grey is a straight line in both spaces, so the room
            // left can be measured in the working space.
            let lowest = rgb[0].min(rgb[1]).min(rgb[2]);
            let gain = vibrance_gain(wide, (y - lowest) / y, self.vibrance);
            wide = wide.map(|v| y + gain * (v - y));
        }
        if self.saturation != 0.0 {
            wide = saturate(wide, self.saturation);
        }
        multiply(&FROM_WIDE, wide).map(|v| v.max(0.0))
    }
}

fn multiply(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn luma(p: [f32; 3]) -> f32 {
    LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2]
}

fn saturate(pixel: [f32; 3], amount: f32) -> [f32; 3] {
    let inside = pixel.map(|v| v.max(0.0));
    let y = luma(inside);
    let peak = inside[0].max(inside[1]).max(inside[2]).max(1.0);
    std::array::from_fn(|c| {
        let limit = peak * (1.0 - LUMA[c]);
        let moved = (y + ((1.0 + amount) * (inside[c] - y)).max(-limit).min(limit)).max(0.0);
        // What lies outside ProPhoto keeps its place, but fades towards grey.
        moved + (pixel[c] - inside[c]) * (1.0 + amount.min(0.0))
    })
}

/// How far Vibrance scales the distance from grey. `fullness` is 0 for grey
/// and 1 at the edge of the working space.
fn vibrance_gain(wide: [f32; 3], fullness: f32, amount: f32) -> f32 {
    let p = wide.map(|v| v.max(0.0));
    let value = p[0].max(p[1]).max(p[2]);
    let spread = value - p[0].min(p[1]).min(p[2]);
    let saturation = spread / value;
    if amount < 0.0 {
        // Pale colours lose most: at -60 about 65 % against 50 % for rich ones.
        let keep = (1.0 + 0.95 * amount).max(0.0);
        return ((1.244 - 0.423 * saturation) * keep.ln()).exp();
    }
    let pale = 1.0 - saturation;
    let room = 1.4 * pale * (0.45 + 0.55 * pale);
    let gain = 1.0 + amount * room * brightness_weight(value) * skin_weight(p, value, spread);
    roll_off(fullness, gain)
}

/// 1 near a value of 0.1, down to 0 in black, and fading slowly above middle
/// grey. Scene white lies well above 1, so there is no hard end.
fn brightness_weight(value: f32) -> f32 {
    let dark = value * value / (value * value + 0.0004);
    let bright = value / 0.6;
    dark / (0.896 * (1.0 + bright * bright.sqrt()))
}

/// 0.27 on skin hues, 1 from yellow round to magenta.
fn skin_weight(p: [f32; 3], value: f32, spread: f32) -> f32 {
    if !(spread > 0.0) {
        return 1.0;
    }
    let [r, g, b] = p;
    // Degrees either side of red.
    let hue = 60.0 * if r >= value {
        (g - b) / spread
    } else if g >= value {
        2.0 + (b - r) / spread
    } else {
        let hue = 4.0 + (r - g) / spread;
        if hue > 3.0 { hue - 6.0 } else { hue }
    };
    let away = if hue >= 0.0 { smoothstep((hue - 30.0) / 20.0) } else { smoothstep(-hue / 55.0) };
    0.27 + 0.73 * away
}

fn smoothstep(x: f32) -> f32 {
    let t = x.max(0.0).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bend a gain above 1 so that a colour nears the edge of the working space
/// without passing it. A gain of 1 always stays 1.
fn roll_off(fullness: f32, gain: f32) -> f32 {
    let knee = fullness.max(0.85);
    let target = fullness * gain;
    let room = 1.0 - knee;
    if target <= knee {
        gain
    } else if room < 1.0e-6 {
        1.0
    } else {
        (knee + room * (1.0 - (-(target - knee) / room).exp())) / fullness
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hsv(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
        let wide = std::array::from_fn(|c| {
            let k = ([5.0, 3.0, 1.0][c] + hue / 60.0).rem_euclid(6.0);
            value * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))
        });
        multiply(&FROM_WIDE, wide)
    }

    fn gain(rgb: [f32; 3], vibrance: f32) -> f32 {
        let distance = |rgb: [f32; 3]| {
            let p = multiply(&TO_WIDE, rgb);
            p.map(|v| (v - luma(p)).abs()).into_iter().fold(0.0, f32::max)
        };
        distance(Controls { vibrance, saturation: 0.0 }.pixel(rgb)) / distance(rgb)
    }

    fn near(a: f32, b: f32, tolerance: f32) {
        assert!((a - b).abs() <= tolerance, "{a} is not within {tolerance} of {b}");
    }

    #[test]
    fn matrices_are_inverses_and_keep_grey() {
        for v in [[0.2, 0.5, 0.9], [1.0; 3], [4.0, 0.0, 0.1]] {
            let back = multiply(&FROM_WIDE, multiply(&TO_WIDE, v));
            for c in 0..3 { near(back[c], v[c], 4.0e-6); }
        }
        near(LUMA.iter().sum(), 1.0, 1.0e-6);
    }

    #[test]
    fn zero_changes_nothing_and_alpha_is_kept() {
        let mut pixels = vec![0.2, 0.4, 0.1, 0.7, -0.1, 3.0, 0.0, 0.25];
        let before = pixels.clone();
        Controls::default().apply(&mut pixels);
        assert_eq!(pixels, before);
        Controls { vibrance: 0.5, saturation: -0.3 }.apply(&mut pixels);
        assert_eq!((pixels[3], pixels[7]), (0.7, 0.25));
        assert_ne!(pixels[..3], before[..3]);
    }

    #[test]
    fn grey_stays_grey_and_black_stays_black() {
        for amount in [-1.0, -0.6, 0.3, 1.0] {
            for level in [0.0, 1.0e-5, 0.01, 0.18, 1.0, 6.0] {
                for controls in [
                    Controls { vibrance: amount, saturation: 0.0 },
                    Controls { vibrance: 0.0, saturation: amount },
                    Controls { vibrance: amount, saturation: amount },
                ] {
                    for v in controls.pixel([level; 3]) { near(v, level, 2.0e-6 * level.max(0.001)); }
                }
            }
        }
    }

    #[test]
    fn saturation_reaches_monochrome_and_doubles() {
        let rgb = [0.30, 0.22, 0.15];
        let y = luma(multiply(&TO_WIDE, rgb));
        for v in (Controls { vibrance: 0.0, saturation: -1.0 }).pixel(rgb) { near(v, y, 1.0e-6); }
        let double = Controls { vibrance: 0.0, saturation: 1.0 }.pixel(rgb);
        for c in 0..3 { near(double[c], y + 2.0 * (rgb[c] - y), 2.0e-6); }
    }

    #[test]
    fn vibrance_moves_pale_colours_most() {
        for amount in [0.3, 0.6, 1.0] {
            let gains = [0.06, 0.2, 0.45, 0.7].map(|s| gain(from_hsv(140.0, s, 0.1), amount));
            assert!(gains.windows(2).all(|g| g[0] > g[1]) && gains[3] > 1.0, "{gains:?}");
        }
        near(gain(from_hsv(140.0, 0.06, 0.1), 0.6), 1.77, 0.04);
        // Pale loses about 65 % at -60, rich about 50 %.
        near(gain(from_hsv(140.0, 0.02, 0.1), -0.6), 0.35, 0.02);
        near(gain(from_hsv(140.0, 0.8, 0.1), -0.6), 0.465, 0.03);
    }

    #[test]
    fn skin_is_spared_only_when_adding_colour() {
        let on = |hue| gain(from_hsv(hue, 0.2, 0.3), 0.6) - 1.0;
        near(on(20.0) / on(140.0), 0.27, 0.02);
        near(on(60.0) / on(140.0), 1.0, 0.02);
        assert!(on(40.0) > on(35.0) && on(35.0) > on(30.0));
        near(gain(from_hsv(20.0, 0.2, 0.3), -0.6), gain(from_hsv(140.0, 0.2, 0.3), -0.6), 0.002);
    }

    #[test]
    fn bright_colours_get_little_vibrance() {
        let on = |value| gain(from_hsv(220.0, 0.2, value), 0.6) - 1.0;
        assert!(on(0.1) > on(0.4) && on(0.4) > on(1.0) && on(1.0) > on(4.0));
        assert!(on(4.0) < 0.05 && on(0.004) < 0.05);
    }

    #[test]
    fn vibrance_never_leaves_the_working_space() {
        for hue in 0..72 {
            for s in 0..=20 {
                let rgb = from_hsv(hue as f32 * 5.0, s as f32 / 20.0, 0.1).map(|v| v.max(0.0));
                let y = luma(multiply(&TO_WIDE, rgb));
                let out = Controls { vibrance: 1.0, saturation: 0.0 }.pixel(rgb);
                // Luminance would rise if a channel had been cut off at zero.
                near(luma(multiply(&TO_WIDE, out)), y, 2.0e-6);
            }
        }
    }

    /// No bands, hue breaks or jumps along hue, saturation, value and the slider.
    #[test]
    fn both_controls_are_smooth() {
        let largest_step = |points: Vec<[f32; 3]>| {
            points.windows(2).flat_map(|w| (0..3).map(move |c| (w[1][c] - w[0][c]).abs())).fold(0.0, f32::max)
        };
        for amount in [-1.0, -0.5, 0.5, 1.0] {
            for controls in [Controls { vibrance: amount, saturation: 0.0 }, Controls { vibrance: 0.0, saturation: amount }] {
                for s in [0.05, 0.3, 0.7] {
                    let hues: Vec<_> = (0..=3600).map(|i| from_hsv(i as f32 / 10.0, s, 0.3)).collect();
                    let out = hues.iter().map(|&p| controls.pixel(p)).collect();
                    assert!(largest_step(out) < 4.0 * largest_step(hues) + 1.0e-6, "hue, {controls:?}, {s}");
                }
                for hue in [0.0, 30.0, 45.0, 200.0, 350.0] {
                    for saturations in [true, false] {
                        let ramp: Vec<_> = (0..=2000).map(|i| {
                            let t = i as f32 / 2000.0;
                            if saturations { from_hsv(hue, 0.8 * t, 0.3) } else { from_hsv(hue, 0.3, 2.0 * t) }
                        }).collect();
                        let out = ramp.iter().map(|&p| controls.pixel(p)).collect();
                        assert!(largest_step(out) < 4.0 * largest_step(ramp) + 1.0e-6, "ramp, {controls:?}, {hue}");
                    }
                }
            }
        }
        for rgb in [from_hsv(25.0, 0.3, 0.2), from_hsv(220.0, 0.9, 0.5), [0.0, 0.3, 0.0]] {
            for vibrance in [true, false] {
                let out = (-1000..=1000).map(|i| {
                    let a = i as f32 / 1000.0;
                    if vibrance { Controls { vibrance: a, saturation: 0.0 } } else { Controls { vibrance: 0.0, saturation: a } }.pixel(rgb)
                }).collect();
                assert!(largest_step(out) < 0.003, "slider, {rgb:?}");
            }
        }
    }

    #[test]
    fn odd_pixels_stay_finite() {
        let all = Controls { vibrance: 1.0, saturation: 1.0 };
        for rgb in [[0.0, 0.0, 0.5], [1.0e-30, 0.0, 0.0], [1.0e6, 0.0, 3.0], [-0.2, 0.1, 0.4], [-1.0, -1.0, -1.0]] {
            for controls in [all, Controls { vibrance: -1.0, saturation: -1.0 }] {
                assert!(controls.pixel(rgb).iter().all(|v| v.is_finite()), "{rgb:?}");
            }
        }
    }

    const AMOUNTS: [(f32, f32); 9] = [
        (0.6, 0.0), (1.0, 0.0), (-0.6, 0.0), (-1.0, 0.0), (0.0, 0.6), (0.0, 1.0), (0.0, -1.0), (0.4, -0.3), (-0.2, 0.7),
    ];

    #[test]
    fn eight_pixels_match_one_by_one() {
        let mut pixels = lx_vmath::testing::Random::new(833).pixels(4_099);
        for odd in [f32::NAN, f32::INFINITY, -0.0, 0.0, -0.3, 1.0e-30, 1.0e30] {
            for lane in 0..3 {
                let mut pixel = [0.2, 0.3, 0.1, 1.0];
                pixel[lane] = odd;
                pixels.extend(pixel);
            }
            pixels.extend([odd, odd, odd, odd]);
        }
        for level in 0..400 {
            pixels.extend(from_hsv(level as f32 * 7.3, (level % 21) as f32 / 20.0, 0.004 * level as f32));
            pixels.push(0.5);
        }
        for (vibrance, saturation) in AMOUNTS {
            let controls = Controls { vibrance, saturation };
            let (mut fast, mut plain) = (pixels.clone(), pixels.clone());
            controls.apply(&mut fast);
            controls.apply_scalar(&mut plain);
            for (i, (a, b)) in fast.iter().zip(&plain).enumerate() {
                assert!(a == b || a.is_nan() && b.is_nan(), "{controls:?}, {:?}: {a:e} vs {b:e}", &pixels[i / 4 * 4..][..4]);
            }
        }
    }

    /// `cargo test --release -p lx-vibrance speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let pixels: Vec<f32> = (0..2_000_000).flat_map(|i| {
            let [r, g, b] = from_hsv(i as f32 * 0.013, (i % 97) as f32 / 97.0, (i % 89) as f32 / 60.0);
            [r, g, b, 1.0]
        }).collect();
        for (vibrance, saturation) in AMOUNTS {
            let controls = Controls { vibrance, saturation };
            let time = |f: &dyn Fn(&mut [f32])| (0..7).map(|_| {
                let mut work = pixels.clone();
                let start = std::time::Instant::now();
                f(&mut work);
                start.elapsed().as_secs_f64() * 1e3
            }).fold(f64::MAX, f64::min);
            println!("{controls:?}: 2 MP one thread {:.2} ms, plain {:.2}, all threads {:.2}",
                time(&|w| controls.apply(w)), time(&|w| controls.apply_scalar(w)), time(&|w| controls.apply_parallel(w)));
        }
    }

    #[test]
    fn parallel_equals_serial() {
        let mut a: Vec<f32> = (0..40_000).map(|i| (i * 7919 % 1000) as f32 / 700.0).collect();
        let mut b = a.clone();
        let controls = Controls { vibrance: 0.6, saturation: 0.2 };
        controls.apply(&mut a);
        controls.apply_parallel(&mut b);
        assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
