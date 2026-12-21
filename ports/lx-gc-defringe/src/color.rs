// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard 0.14.1 by Jess Olmstead and contributors.

pub const LMS_TO_LAB: [[f32; 3]; 3] = [
    [0.210_454_26, 0.793_617_8, -0.004_072_047],
    [1.977_998_5, -2.428_592_2, 0.450_593_7],
    [0.025_904_037, 0.782_771_77, -0.808_675_77],
];
/// Its inverse.
pub const LAB_TO_LMS: [[f32; 3]; 3] = [
    [1.0, 0.396_337_78, 0.215_803_76],
    [1.0, -0.105_561_346, -0.063_854_17],
    [1.0, -0.089_484_18, -1.291_485_5],
];

/// Oklab for the working space: Rec.2020, linear, to Oklab's
/// LMS and back. Ottosson's sRGB matrices composed with the working
/// space's matrix to sRGB, so a working-space pixel reaches Oklab in
/// one multiply and a cube root.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    pub to_lms: [[f32; 3]; 3],
    pub from_lms: [[f32; 3]; 3],
}

impl Default for Oklab {
    fn default() -> Self {
        Self::for_working_space()
    }
}

impl Oklab {
    pub fn for_working_space() -> Self {
        Self {
            to_lms: TO_LMS,
            from_lms: FROM_LMS,
        }
    }

    /// A working-space pixel as Oklab: lightness, a, b. A negative
    /// channel keeps its sign through the cube root, which is what the
    /// viewport's shader does and what keeps the round trip whole on
    /// scene values outside the space.
    #[inline]
    pub fn of(&self, c: [f32; 3]) -> [f32; 3] {
        let lms = apply3(&self.to_lms, c).map(|v| v.abs().cbrt().copysign(v));
        apply3(&LMS_TO_LAB, lms)
    }

    /// Back to the working space.
    #[inline]
    pub fn to_rgb(&self, lab: [f32; 3]) -> [f32; 3] {
        let lms = apply3(&LAB_TO_LMS, lab).map(|v| v * v * v);
        apply3(&self.from_lms, lms)
    }
}

/// A three by three matrix on a color, rows.
#[inline]
pub fn apply3(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

// Rec.2020 matrices captured from GreyCard's Oklab::for_working_space.
const TO_LMS: [[f32; 3]; 3] = [
    [
        f32::from_bits(0x3f1de2ac),
        f32::from_bits(0x3eb86c84),
        f32::from_bits(0x3cbce218),
    ],
    [
        f32::from_bits(0x3e87be60),
        f32::from_bits(0x3f22c654),
        f32::from_bits(0x3dcad3dc),
    ],
    [
        f32::from_bits(0x3dccff1b),
        f32::from_bits(0x3e50c87c),
        f32::from_bits(0x3f322dfe),
    ],
];
const FROM_LMS: [[f32; 3]; 3] = [
    [
        f32::from_bits(0x4008f532),
        f32::from_bits(0xbf9f8b0c),
        f32::from_bits(0x3dda0a80),
    ],
    [
        f32::from_bits(0xbf627da5),
        f32::from_bits(0x400a725d),
        f32::from_bits(0xbe8e97a1),
    ],
    [
        f32::from_bits(0xbd46ff1b),
        f32::from_bits(0xbee8ac92),
        f32::from_bits(0x3fc0631c),
    ],
];
