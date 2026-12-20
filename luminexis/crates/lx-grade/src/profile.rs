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
        let [shadow, highlight, half_width] = [(35.0 + 16.0) / 116.0, (70.0 + 16.0) / 116.0, 3.0 / 116.0];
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
