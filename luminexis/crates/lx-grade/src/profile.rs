//! Stored native display-referred Live parameters.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Handle {
    pub hue: f32,
    pub radius: f32,
    pub luminance: f32,
}

/// Mask pivots in the cube root of relative D65 luminance (CIE L* above the toe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossovers {
    shadow: f32,
    highlight: f32,
    half_width: f32,
}

impl Default for Crossovers {
    fn default() -> Self {
        let [shadow, highlight, half_width] =
            [(35.0 + 16.0) / 116.0, (70.0 + 16.0) / 116.0, 3.0 / 116.0];
        Self {
            shadow,
            highlight,
            half_width,
        }
    }
}

impl Crossovers {
    /// Positive balance gives highlights more of the tonal range. The
    /// widest ramps still leave both end zones and a pure midtone interval.
    pub fn from_controls(blending: f32, balance: f32) -> Self {
        let b = blending.clamp(0., 100.);
        let width = if b <= 50. {
            0.5 + b * 0.05
        } else {
            3. + (b - 50.) * 0.24
        };
        let shift = balance.clamp(-100., 100.) * 0.14;
        Self {
            shadow: (51. - shift) / 116.,
            highlight: (86. - shift) / 116.,
            half_width: width / 116.,
        }
    }

    pub fn controls(self) -> [f32; 2] {
        let w = self.half_width * 116.;
        let b = if w <= 3. {
            (w - 0.5) / 0.05
        } else {
            50. + (w - 3.) / 0.24
        };
        [
            b.round().clamp(0., 100.),
            ((51. - self.shadow * 116.) / 0.14)
                .round()
                .clamp(-100., 100.),
        ]
    }

    pub fn new(shadow: f32, highlight: f32, half_width: f32) -> Option<Self> {
        (half_width > 0.0
            && shadow >= half_width
            && highlight <= 1.0 - half_width
            && highlight - shadow >= 2.0 * half_width)
            .then_some(Self {
                shadow,
                highlight,
                half_width,
            })
    }

    pub fn values(self) -> [f32; 3] {
        [self.shadow, self.highlight, self.half_width]
    }

    pub fn weights(self, y: f32) -> [f32; 3] {
        let x = y;
        let s = 1.0
            - smoothstep(
                self.shadow - self.half_width,
                self.shadow + self.half_width,
                x,
            );
        let h = smoothstep(
            self.highlight - self.half_width,
            self.highlight + self.half_width,
            x,
        );
        [s, 1.0 - s - h, h]
    }
}

/// The variant identifies the operator and calibration version in edit history.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GradeV1 {
    pub curve: crate::curve::Curves,
    pub handles: [Handle; 3],
    pub crossovers: Crossovers,
}

impl GradeV1 {
    pub fn is_identity(&self) -> bool {
        self.curve.is_identity() && self.wheels_neutral()
    }
    pub fn wheels_neutral(&self) -> bool {
        self.handles
            .iter()
            .all(|h| h.radius == 0.0 && h.luminance == 0.0)
    }
}

#[test]
fn controls_keep_legacy_grade_and_partition() {
    let mut grade = GradeV1::default();
    grade.handles[0].radius = 0.6;
    grade.handles[2].hue = 190.;
    grade.handles[2].radius = 0.4;
    let input: Vec<_> = (0..256)
        .flat_map(|i| [i as f32 / 255., 0.1, 0.3, 1.])
        .collect();
    let mut legacy = input.clone();
    crate::process(&input, &mut legacy, &grade);
    grade.crossovers = Crossovers::from_controls(50., 0.);
    assert_eq!(grade.crossovers, Crossovers::default());
    let mut actual = input.clone();
    crate::process(&input, &mut actual, &grade);
    assert!(
        actual
            .iter()
            .zip(legacy)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    for b in [0., 25., 50., 75., 100.] {
        for balance in [-100., 0., 100.] {
            let c = Crossovers::from_controls(b, balance);
            assert_eq!(c.controls(), [b, balance]);
            assert!(Crossovers::new(c.shadow, c.highlight, c.half_width).is_some());
            for i in 0..=1000 {
                let w = c.weights(i as f32 / 1000.);
                assert!(w.iter().all(|&v| (0.0..=1.0).contains(&v)));
                assert_eq!(w.iter().sum::<f32>(), 1.);
            }
        }
    }
}

pub(super) fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
