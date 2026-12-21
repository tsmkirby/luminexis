// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{CameraIdentity, Matrix3, Matrix4, tables};

/// darktable's colorin.type parameter ABI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ProfileKind {
    File = 0,
    Srgb = 1,
    AdobeRgb = 2,
    LinearRec709 = 3,
    LinearRec2020 = 4,
    Xyz = 5,
    Lab = 6,
    Infrared = 7,
    Display = 8,
    EmbeddedIcc = 9,
    EmbeddedMatrix = 10,
    StandardMatrix = 11,
    EnhancedMatrix = 12,
    VendorMatrix = 13,
    AlternateMatrix = 14,
    Brg = 15,
    Export = 16,
    Softproof = 17,
    Work = 18,
    Display2 = 19,
    Rec709 = 20,
    ProphotoRgb = 21,
    PqRec2020 = 22,
    HlgRec2020 = 23,
    PqP3 = 24,
    HlgP3 = 25,
    DisplayP3 = 26,
}

#[derive(Clone, Copy, Debug, Default)]
pub enum RasterProfile {
    #[default]
    None,
    /// An already-loaded image profile, or one read from a format using ICC.
    Icc,
    Pfm,
    /// The shipped libpng build keeps cICP as unknown, so PNG uses ICC or EXIF/LDR.
    Png {
        icc: bool,
    },
    AvifHeif {
        icc: bool,
        cicp: Option<Cicp>,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Cicp {
    pub primaries: u8,
    pub transfer: u8,
}

impl Cicp {
    pub fn profile(self) -> Option<ProfileKind> {
        use ProfileKind::*;
        Some(match (self.primaries, self.transfer) {
            (1, 13) => Srgb,
            (1, 1 | 6 | 14 | 15) => Rec709,
            (1, 8) => LinearRec709,
            (9, 8) => LinearRec2020,
            (9, 16) => PqRec2020,
            (9, 18) => HlgRec2020,
            (12, 16) => PqP3,
            (12, 18) => HlgP3,
            (12, 13) => DisplayP3,
            (10, 8) => Xyz,
            _ => return None,
        })
    }
}

impl RasterProfile {
    fn kind(self) -> Option<ProfileKind> {
        use ProfileKind::*;
        match self {
            Self::None => None,
            Self::Icc => Some(EmbeddedIcc),
            Self::Pfm => Some(LinearRec709),
            Self::Png { icc } => icc.then_some(EmbeddedIcc),
            Self::AvifHeif { icc, cicp } => icc
                .then_some(EmbeddedIcc)
                .or_else(|| cicp.and_then(Cicp::profile)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum ExifColorSpace {
    #[default]
    Unspecified,
    Srgb,
    AdobeRgb,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ImageProfile {
    pub raster: RasterProfile,
    pub exif: ExifColorSpace,
    pub four_bayer: bool,
    pub monochrome: bool,
    pub ldr: bool,
    /// RAW or sRAW with matrix correction enabled.
    pub raw: bool,
    pub hdr: bool,
    pub embedded_matrix: Option<Matrix3>,
    pub standard_matrix: Option<Matrix4>,
}

impl ImageProfile {
    pub fn default_kind(self) -> ProfileKind {
        use ProfileKind::*;
        if let Some(profile) = self.raster.kind() {
            profile
        } else if self.four_bayer {
            LinearRec2020
        } else if self.monochrome {
            LinearRec709
        } else if matches!(self.exif, ExifColorSpace::Srgb) {
            Srgb
        } else if matches!(self.exif, ExifColorSpace::AdobeRgb) {
            AdobeRgb
        } else if self.ldr {
            Srgb
        } else if self
            .embedded_matrix
            .is_some_and(|matrix| matrix[0].is_finite())
        {
            EmbeddedMatrix
        } else if self.raw {
            StandardMatrix
        } else if self.hdr {
            LinearRec709
        } else {
            Srgb
        }
    }

    /// Follow colorin's fallbacks for absent matrices or ICCs. The importer
    /// and CMS supply ICC availability and whether the profile opens.
    pub fn resolve(
        self,
        camera: &CameraIdentity<'_>,
        kind: ProfileKind,
        embedded_icc: IccState,
        file_available: bool,
    ) -> InputProfile {
        use ProfileKind::*;
        match kind {
            EnhancedMatrix | VendorMatrix | AlternateMatrix => {
                if let Some(profile) = measured_profile(&camera.make_model(), kind) {
                    return InputProfile::Measured(kind, profile);
                }
                self.resolve(camera, EmbeddedIcc, embedded_icc, file_available)
            }
            EmbeddedIcc => match embedded_icc {
                IccState::Missing => {
                    self.resolve(camera, EmbeddedMatrix, embedded_icc, file_available)
                }
                IccState::Invalid => InputProfile::Builtin(LinearRec709),
                IccState::Available => InputProfile::EmbeddedIcc,
            },
            EmbeddedMatrix => match self.embedded_matrix.filter(|matrix| matrix[0].is_finite()) {
                Some(matrix) => InputProfile::CameraMatrix(EmbeddedMatrix, matrix),
                None => self.resolve(camera, StandardMatrix, embedded_icc, file_available),
            },
            StandardMatrix => match self.standard_matrix {
                Some(matrix) if matrix[0].is_finite() && matrix[..9].iter().any(|&x| x != 0.0) => {
                    InputProfile::CameraMatrix(StandardMatrix, std::array::from_fn(|i| matrix[i]))
                }
                _ => InputProfile::Builtin(LinearRec709),
            },
            File if file_available => InputProfile::File,
            File | Display | Display2 | Export | Softproof | Work => {
                InputProfile::Builtin(LinearRec709)
            }
            Lab => InputProfile::Bypass,
            _ => InputProfile::Builtin(kind),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IccState {
    Missing,
    Invalid,
    Available,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputProfile {
    Builtin(ProfileKind),
    EmbeddedIcc,
    File,
    CameraMatrix(ProfileKind, Matrix3),
    Measured(ProfileKind, MeasuredProfile),
    Bypass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeasuredProfile {
    /// RGB primary XYZ values, in that order, as stored in colormatrices.c.
    pub primaries: [[i32; 3]; 3],
    pub white: [i32; 3],
}

impl MeasuredProfile {
    /// White point then RGB primaries, in the xyY representation passed to CMS.
    pub fn xyy(self) -> [[f64; 3]; 4] {
        let xy = |point: [i32; 3]| {
            let sum = (point[0] + point[1] + point[2]) as f32;
            [
                f64::from(point[0] as f32 / sum),
                f64::from(point[1] as f32 / sum),
                1.0,
            ]
        };
        [
            xy(self.white),
            xy(self.primaries[0]),
            xy(self.primaries[1]),
            xy(self.primaries[2]),
        ]
    }
}

pub fn measured_profile(make_model: &str, kind: ProfileKind) -> Option<MeasuredProfile> {
    let entries = match kind {
        ProfileKind::EnhancedMatrix => tables::PROFILED,
        ProfileKind::VendorMatrix => tables::VENDOR,
        ProfileKind::AlternateMatrix => tables::ALTERNATE,
        _ => return None,
    };
    entries
        .iter()
        .find(|(name, _)| {
            if kind == ProfileKind::EnhancedMatrix {
                name.eq_ignore_ascii_case(make_model)
            } else {
                *name == make_model
            }
        })
        .map(|(_, data)| *data)
}
