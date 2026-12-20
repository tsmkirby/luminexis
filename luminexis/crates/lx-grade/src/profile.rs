//! Stored Live parameters and the measured v1 calibration.

mod coefficients {
    include!("profile_v1.in");
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Handle {
    pub hue: f32,
    pub radius: f32,
    pub luminance: f32,
}

/// Mask pivots in scene-referred Filmlight Y raised to the stock mask exponent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossovers {
    shadow: f32,
    highlight: f32,
    half_width: f32,
}

impl Default for Crossovers {
    fn default() -> Self {
        let [shadow, highlight, half_width] = coefficients::CROSSOVERS;
        Self {
            shadow,
            highlight,
            half_width,
        }
    }
}

impl Crossovers {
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
        let x = y.max(0.0).powf(super::MASK_GAMMA);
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
    pub handles: [Handle; 3],
    pub crossovers: Crossovers,
}

impl GradeV1 {
    pub fn is_identity(self) -> bool {
        self.handles
            .iter()
            .all(|h| h.radius == 0.0 && h.luminance == 0.0)
    }
}

pub(super) fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fourier<const N: usize>(coeff: &[f32; N], theta: f32) -> f32 {
    let mut result = coeff[0];
    for (index, pair) in coeff[1..].chunks_exact(2).enumerate() {
        let (s, c) = (theta * (index + 1) as f32).sin_cos();
        result += pair[0] * c + pair[1] * s;
    }
    result
}

fn response_curve(coeff: &[[f32; 13]; 3], theta: f32, radius: f32) -> f32 {
    let r = radius.clamp(0.0, 1.0) - 0.5;
    fourier(&coeff[0], theta)
        + r * (fourier(&coeff[1], theta) + r * fourier(&coeff[2], theta))
}

pub(super) fn ych(zone: usize, handle: Handle, step: super::CalibrationStep) -> (f32, f32) {
    let theta = if coefficients::OKLAB_BASIS {
        lx_chroma::wheel::wheel_to_oklab(f64::from(handle.hue)).to_radians() as f32
    } else {
        handle.hue.to_radians()
    };
    let angle = if step == super::CalibrationStep::Stock {
        super::deg2radf(handle.hue - 30.0)
    } else {
        theta + response_curve(&coefficients::HUE[zone], theta, handle.radius)
    };
    let gain = if step >= super::CalibrationStep::HueGain {
        response_curve(&coefficients::GAIN[zone], theta, handle.radius).exp()
    } else {
        1.0
    };
    let chroma = handle.radius.clamp(0.0, 1.0) * gain;
    (angle, chroma.min(1.0))
}
