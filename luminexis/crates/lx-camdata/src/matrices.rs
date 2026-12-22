// SPDX-License-Identifier: GPL-3.0-or-later

use lx_rawspeed::adt::Rational;
use lx_rawspeed::tiff::{TiffIfd, TiffTag};

use crate::tables::{ADOBE, CANON_MODEL_IDS, ILLUMINANTS};

pub type Matrix3 = [f32; 9];
pub type Matrix4 = [f32; 12];

const RGB_TO_XYZ: [[f64; 3]; 3] = [
    [0.412453, 0.357580, 0.180423],
    [0.212671, 0.715160, 0.072169],
    [0.019334, 0.119193, 0.950227],
];

/// The four-plane form of `dt_colorspaces_conversion_matrices_rgb`.
pub fn four_color_camera_to_rgb(matrix: Matrix4) -> Option<[[f64; 4]; 3]> {
    let rgb_to_camera: [[f64; 3]; 4] = std::array::from_fn(|row| {
        let [x, y, z] = std::array::from_fn(|j| f64::from(matrix[row * 3 + j]));
        let columns = std::array::from_fn(|j| {
            x * RGB_TO_XYZ[0][j] + y * RGB_TO_XYZ[1][j] + z * RGB_TO_XYZ[2][j]
        });
        let [r, g, b] = columns;
        columns.map(|value| value / (r + (g + b)))
    });
    // colorspaces.c:2317. Form the normal matrix, then eliminate it in place
    // with the identity on the right-hand side.
    let mut work: [[f64; 6]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if j < 3 {
                rgb_to_camera.iter().map(|row| row[i] * row[j]).sum()
            } else {
                f64::from(j == i + 3)
            }
        })
    });
    for i in 0..3 {
        let pivot = work[i][i];
        let normalized = work[i].map(|value| value / pivot);
        work[i] = normalized;
        for (k, row) in work.iter_mut().enumerate() {
            if k != i {
                let factor = row[i];
                for (value, base) in row.iter_mut().zip(normalized) {
                    *value -= base * factor;
                }
            }
        }
    }
    let result = std::array::from_fn(|i| std::array::from_fn(|j| {
        work[i][3..].iter().zip(rgb_to_camera[j]).map(|(&a, b)| a * b).sum::<f64>()
    }));
    result.iter().flatten().all(|n| n.is_finite()).then_some(result)
}

/// Camera multipliers from `colorspaces.c:dt_colorspaces_conversion_matrices_rgb`.
/// An embedded matrix supplies three channels. The C code leaves its fourth row
/// uninitialized, so use a zero row when there is no fourth-channel calibration.
pub fn daylight_multipliers(standard: Option<Matrix4>, embedded: Option<Matrix3>) -> Option<[f64; 4]> {
    let matrix = if let Some(embedded) = embedded.filter(|matrix| matrix[0].is_finite()) {
        std::array::from_fn(|i| embedded.get(i).copied().unwrap_or(0.0))
    } else {
        standard.filter(|matrix| matrix[0].is_finite())?
    };
    Some(std::array::from_fn(|i| {
        let [x, y, z] = std::array::from_fn(|j| f64::from(matrix[i * 3 + j]));
        let column = |j: usize| {
            x * RGB_TO_XYZ[0][j] + y * RGB_TO_XYZ[1][j] + z * RGB_TO_XYZ[2][j]
        };
        1.0 / (column(0) + (column(1) + column(2)))
    }))
}

const IDENTITY: Matrix3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
const UNKNOWN: usize = 0;
const D65: usize = 21;
const OTHER: usize = ILLUMINANTS.len() - 1;

/// Convert the decoder's matrix (from XML or DNG) as imageio_rawspeed does.
pub fn rawspeed_matrix(values: &[Rational<i32>]) -> Matrix4 {
    let mut matrix = [0.0; 12];
    for (out, value) in matrix.iter_mut().zip(values) {
        *out = value.numerator as f32 / value.denominator as f32;
    }
    matrix
}

/// The LibRaw table uses its maker identifier name and its normalized model.
/// Prefer an actual decoder-provided cam_xyz matrix when available.
pub fn libraw_adobe_matrix(maker_id: &str, normalized_model: &str) -> Option<Matrix4> {
    let (_, _, values) = ADOBE.iter().find(|(maker, prefix, _)| {
        maker_id == *maker
            && normalized_model
                .as_bytes()
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
    })?;
    // Shipped LibRaw uses MULPS with the rounded reciprocal of 10000.
    (values[0] != 0).then(|| values.map(|value| value as f32 * f32::from_bits(0x38d1_b717)))
}

/// Resolve the Canon variant of LibRaw's standard matrix from CR3 metadata.
pub fn canon_libraw_matrix(exif_model: &str, model_id: Option<u32>) -> Option<Matrix4> {
    let model = exif_model.strip_prefix("Canon ").unwrap_or(exif_model);
    let model = if model == "EOS Ra" {
        model
    } else {
        CANON_MODEL_IDS
            .iter()
            .find(|(id, _)| Some(*id) == model_id)
            .map_or(model, |(_, model)| *model)
    };
    libraw_adobe_matrix("Canon", model)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DngIlluminant {
    pub code: u16,
    pub color_matrix: Option<Matrix3>,
    pub camera_calibration: Option<Matrix3>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DngCalibration {
    pub analog_balance: Option<[f32; 3]>,
    pub illuminants: [DngIlluminant; 3],
}

impl DngCalibration {
    /// Read the EXIF Image IFD using the already-parsed native TIFF metadata.
    pub fn from_ifd(ifd: &TiffIfd<'_>) -> Self {
        fn values<const N: usize>(ifd: &TiffIfd<'_>, tag: u16) -> Option<[f32; N]> {
            let entry = ifd.entry(TiffTag(tag)).ok()?;
            if entry.count != N as u32 {
                return None;
            }
            let mut values = [0.0; N];
            for (i, value) in values.iter_mut().enumerate() {
                *value = entry.get_float(i as u32).ok()?;
            }
            Some(values)
        }
        let illuminants = [
            (50778, 50721, 50723),
            (50779, 50722, 50724),
            (52529, 52531, 52530),
        ];
        Self {
            analog_balance: values(ifd, 50727),
            illuminants: illuminants.map(|(code, matrix, calibration)| DngIlluminant {
                code: ifd
                    .entry(TiffTag(code))
                    .ok()
                    .and_then(|entry| entry.get_u32(0).ok())
                    .unwrap_or(0)
                    .min(u32::from(u16::MAX)) as u16,
                color_matrix: values(ifd, matrix),
                camera_calibration: values(ifd, calibration),
            }),
        }
    }

    pub fn embedded_matrix(self) -> Option<Matrix3> {
        let codes = self
            .illuminants
            .map(|illuminant| match usize::from(illuminant.code) {
                code if code >= OTHER => D65,
                code => code,
            });
        let target = ILLUMINANTS[D65].0;
        let mut best_delta = target;
        let mut best_temp = 0;
        let mut selected = None;
        for (i, code) in codes.into_iter().enumerate() {
            let temp = ILLUMINANTS[code].0;
            let delta = (temp - target).abs();
            if temp > best_temp && delta <= best_delta {
                best_temp = temp;
                best_delta = delta;
                selected = Some((i, code));
            }
        }
        let (i, code) = selected.or_else(|| {
            codes
                .iter()
                .zip(&self.illuminants)
                .position(|(&code, illuminant)| {
                    code == UNKNOWN && illuminant.color_matrix.is_some()
                })
                .map(|i| (i, D65))
        })?;
        let illuminant = self.illuminants[i];
        let calibration = analog_calibration(
            self.analog_balance.unwrap_or([1.0; 3]),
            illuminant.camera_calibration.unwrap_or(IDENTITY),
        );
        let color = multiply(
            calibration,
            illuminant.color_matrix.unwrap_or(IDENTITY),
            false,
        );
        Some(multiply(ILLUMINANTS[code].1, color, true))
    }
}

// The first mat3mul is inlined with the zero off-diagonal entries of AB.
fn analog_calibration([r, g, b]: [f32; 3], cc: Matrix3) -> Matrix3 {
    [
        r * cc[0] + 0.0 * cc[3],
        r * cc[1] + 0.0 * cc[4],
        (r * cc[2] + 0.0 * cc[5]) + 0.0 * cc[8],
        (0.0 * cc[0] + g * cc[3]) + 0.0 * cc[6],
        g * cc[4] + 0.0 * cc[7],
        g * cc[5] + 0.0 * cc[8],
        (cc[3] + cc[0]) * 0.0 + b * cc[6],
        (cc[4] + cc[1]) * 0.0 + b * cc[7],
        (cc[5] + cc[2]) * 0.0 + b * cc[8],
    ]
}

fn multiply(left: Matrix3, right: Matrix3, adaptation: bool) -> Matrix3 {
    std::array::from_fn(|i| {
        let row = i / 3 * 3;
        let col = i % 3;
        let x = left[row] * right[col];
        let y = left[row + 1] * right[3 + col];
        let z = left[row + 2] * right[6 + col];
        // The shipped EXIF object reassociates these adaptation lanes.
        if adaptation && matches!(i, 0..=3 | 7 | 8) {
            (x + z) + y
        } else {
            (x + y) + z
        }
    })
}
