// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blend.c and common/iop_profile.h.

/// One nonlinear input tone curve from the stage's working profile.
#[derive(Clone, Copy, Debug)]
pub struct InputCurve<'a> {
    lut: &'a [f32],
    unbounded: [f32; 3],
}

impl<'a> InputCurve<'a> {
    /// A linear channel should be represented by an absent curve.
    pub fn new(lut: &'a [f32], unbounded: [f32; 3]) -> Option<Self> {
        (lut.len() >= 2 && lut[0] >= 0.0).then_some(Self { lut, unbounded })
    }

    /// LUT and unbounded extrapolation coefficients for a device-side evaluator.
    pub fn coefficients(self) -> (&'a [f32], [f32; 3]) {
        (self.lut, self.unbounded)
    }

    fn apply(self, value: f32) -> f32 {
        if value >= 1.0 {
            let [scale, amplitude, power] = self.unbounded;
            return amplitude * (value * scale).powf(power);
        }
        let last = self.lut.len() - 1;
        let position = (value * last as f32).clamp(0.0, last as f32);
        let index = (position as usize).min(last - 1);
        let fraction = position - index as f32;
        let complement = (1.0 - position) + index as f32;
        self.lut[index] * complement + self.lut[index + 1] * fraction
    }
}

/// Matrix profile selected by the caller for the blend stage.
/// The input matrix maps linear RGB to XYZ D50. A mask-local copy maps to XYZ D65.
#[derive(Clone, Copy, Debug)]
pub struct MaskProfile<'a> {
    matrix_d50: [[f32; 3]; 3],
    matrix_d65: [[f32; 3]; 3],
    curves: [Option<InputCurve<'a>>; 3],
}

impl<'a> MaskProfile<'a> {
    pub fn new(matrix_d50: [[f32; 3]; 3], curves: [Option<InputCurve<'a>>; 3]) -> Self {
        let matrix_d65 = BRADFORD_D50_TO_D65
            .map(|row| std::array::from_fn(|column| dot(row, matrix_d50.map(|r| r[column]))));
        Self {
            matrix_d50,
            matrix_d65,
            curves,
        }
    }

    /// Original matrix Y row and input curves used to select gray.
    pub fn luminance_coefficients(&self) -> ([f32; 3], [Option<InputCurve<'a>>; 3]) {
        (self.matrix_d50[1], self.curves)
    }

    /// Adapted matrix used by the scene perceptual mask channels.
    pub fn xyz_d65_matrix(&self) -> [[f32; 3]; 3] {
        self.matrix_d65
    }

    fn linearize(&self, rgb: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|c| self.curves[c].map_or(rgb[c], |curve| curve.apply(rgb[c])))
    }

    pub(crate) fn luminance(&self, rgb: [f32; 3]) -> f32 {
        dot(self.matrix_d50[1], self.linearize(rgb))
    }

    pub(crate) fn xyz_d65(&self, rgb: [f32; 3]) -> [f32; 3] {
        let linear = self.linearize(rgb);
        self.matrix_d65.map(|row| dot(row, linear))
    }
}

const BRADFORD_D50_TO_D65: [[f32; 3]; 3] = [
    [0.9555766, -0.0230393, 0.0631636],
    [-0.0282895, 1.0099416, 0.0210077],
    [0.0122982, -0.0204830, 1.3299098],
];

/// Prepare the transform used when a scene profile has no usable matrix.
pub fn scene_icc_to_lab(
    profile: &lx_cms::Profile,
    intent: lx_cms::Intent,
) -> Result<lx_cms::Transform, lx_cms::Error> {
    lx_cms::Transform::new(
        profile,
        lx_cms::Format::Rgba,
        &lx_cms::Profile::lab(),
        lx_cms::Format::LabA,
        intent,
        lx_cms::Flags::NONE,
    )
}

pub(crate) fn lab_to_xyz_d65([l, a, b]: [f32; 3]) -> [f32; 3] {
    let y = (l + 16.0) * (1.0 / 116.0);
    let inverse = |x: f32| {
        if x > 0.20689655172413796 {
            x * x * x
        } else {
            (116.0 * x - 16.0) * (1.0 / (24389.0 / 27.0))
        }
    };
    let xyz = [
        0.9642 * inverse(a * (1.0 / 500.0) + y),
        inverse(y),
        0.8249 * inverse(b * (-1.0 / 200.0) + y),
    ];
    BRADFORD_D50_TO_D65.map(|row| dot(row, xyz))
}

fn dot([a, b, c]: [f32; 3], [x, y, z]: [f32; 3]) -> f32 {
    (a * x + b * y) + c * z
}
