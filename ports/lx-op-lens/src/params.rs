// SPDX-License-Identifier: GPL-3.0-or-later

use crate::embedded::{MetadataParams, MetadataVersion};
use crate::{Corrections, LensType, LensfunParams, Mode, VignetteParams};

pub const MODULE_VERSION: i32 = 10;
pub const PARAM_BYTES: usize = 356;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Method {
    EmbeddedMetadata = 0,
    Lensfun = 1,
    OnlyVignette = 2,
}

/// The darktable version 10 parameter ABI, including inactive fields and reserved words.
/// Enum and boolean fields are raw integers so reading and writing preserves old XMP bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct LensParams {
    pub method: i32,
    pub modify_flags: i32,
    pub inverse: i32,
    pub scale: f32,
    pub crop: f32,
    pub focal: f32,
    pub aperture: f32,
    pub distance: f32,
    pub target_geometry: i32,
    pub camera: [u8; 128],
    pub lens: [u8; 128],
    pub tca_override: i32,
    pub tca_red: f32,
    pub tca_blue: f32,
    pub metadata_distortion: f32,
    pub metadata_vignetting: f32,
    pub metadata_tca_red: f32,
    pub metadata_tca_blue: f32,
    pub metadata_legacy_scale: f32,
    pub metadata_version: i32,
    pub metadata_scale: f32,
    pub has_been_set: i32,
    pub vignette: VignetteParams,
    pub reserved: [f32; 2],
}

impl Default for LensParams {
    fn default() -> Self {
        Self {
            method: Method::Lensfun as i32,
            modify_flags: 7,
            inverse: 0,
            scale: 1.0,
            crop: 0.0,
            focal: 0.0,
            aperture: 0.0,
            distance: 0.0,
            target_geometry: LensType::Rectilinear as i32,
            camera: [0; 128],
            lens: [0; 128],
            tca_override: 0,
            tca_red: 1.0,
            tca_blue: 1.0,
            metadata_distortion: 1.0,
            metadata_vignetting: 1.0,
            metadata_tca_red: 1.0,
            metadata_tca_blue: 1.0,
            metadata_legacy_scale: 1.0,
            metadata_version: 0,
            metadata_scale: 1.0,
            has_been_set: 0,
            vignette: VignetteParams::default(),
            reserved: [0.0; 2],
        }
    }
}

impl LensParams {
    pub fn set_camera(&mut self, camera: &str) {
        self.camera.fill(0);
        c_string_copy(&mut self.camera, camera.as_bytes());
    }

    pub fn set_lens(&mut self, lens: &str) {
        self.lens.fill(0);
        c_string_copy(&mut self.lens, lens.as_bytes());
    }

    pub fn selected_method(&self) -> Method {
        match self.method {
            0 => Method::EmbeddedMetadata,
            1 => Method::Lensfun,
            _ => Method::OnlyVignette,
        }
    }

    pub fn lensfun(&self) -> LensfunParams {
        let text = |bytes: &[u8]| {
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).into_owned()
        };
        LensfunParams {
            corrections: Corrections::from_bits(self.modify_flags as u32),
            mode: if self.inverse == 0 {
                Mode::Correct
            } else {
                Mode::Distort
            },
            scale: self.scale,
            crop: self.crop,
            focal: self.focal,
            aperture: self.aperture,
            distance: self.distance,
            target: geometry(self.target_geometry),
            camera: text(&self.camera),
            lens: text(&self.lens),
            tca_override: (self.tca_override != 0).then_some([self.tca_red, self.tca_blue]),
        }
    }

    pub fn metadata(&self) -> MetadataParams {
        MetadataParams {
            corrections: Corrections::from_bits(self.modify_flags as u32),
            version: match self.metadata_version {
                0 => MetadataVersion::V1,
                1 => MetadataVersion::V2,
                invalid => MetadataVersion::Unknown(invalid),
            },
            distortion: self.metadata_distortion,
            vignetting: self.metadata_vignetting,
            tca_red: self.metadata_tca_red,
            tca_blue: self.metadata_tca_blue,
            legacy_scale: self.metadata_legacy_scale,
            scale: self.metadata_scale,
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..PARAM_BYTES)?;
        let f = |offset| f32::from_bits(i32_at(bytes, offset) as u32);
        Some(Self {
            method: i32_at(bytes, 0),
            modify_flags: i32_at(bytes, 4),
            inverse: i32_at(bytes, 8),
            scale: f(12),
            crop: f(16),
            focal: f(20),
            aperture: f(24),
            distance: f(28),
            target_geometry: i32_at(bytes, 32),
            camera: bytes[36..164].try_into().unwrap(),
            lens: bytes[164..292].try_into().unwrap(),
            tca_override: i32_at(bytes, 292),
            tca_red: f(296),
            tca_blue: f(300),
            metadata_distortion: f(304),
            metadata_vignetting: f(308),
            metadata_tca_red: f(312),
            metadata_tca_blue: f(316),
            metadata_legacy_scale: f(320),
            metadata_version: i32_at(bytes, 324),
            metadata_scale: f(328),
            has_been_set: i32_at(bytes, 332),
            vignette: VignetteParams {
                strength: f(336),
                radius: f(340),
                steepness: f(344),
            },
            reserved: [f(348), f(352)],
        })
    }

    pub fn to_bytes(&self) -> [u8; PARAM_BYTES] {
        let mut bytes = [0; PARAM_BYTES];
        for (offset, value) in [
            (0, self.method),
            (4, self.modify_flags),
            (8, self.inverse),
            (32, self.target_geometry),
            (292, self.tca_override),
            (324, self.metadata_version),
            (332, self.has_been_set),
        ] {
            set_word(&mut bytes, offset, value);
        }
        for (offset, value) in [
            (12, self.scale),
            (16, self.crop),
            (20, self.focal),
            (24, self.aperture),
            (28, self.distance),
            (296, self.tca_red),
            (300, self.tca_blue),
            (304, self.metadata_distortion),
            (308, self.metadata_vignetting),
            (312, self.metadata_tca_red),
            (316, self.metadata_tca_blue),
            (320, self.metadata_legacy_scale),
            (328, self.metadata_scale),
            (336, self.vignette.strength),
            (340, self.vignette.radius),
            (344, self.vignette.steepness),
            (348, self.reserved[0]),
            (352, self.reserved[1]),
        ] {
            set_word(&mut bytes, offset, value.to_bits() as i32);
        }
        bytes[36..164].copy_from_slice(&self.camera);
        bytes[164..292].copy_from_slice(&self.lens);
        bytes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migration {
    pub status: i32,
    pub version: i32,
    pub bytes: [u8; PARAM_BYTES],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrationError {
    UnsupportedVersion,
    ShortInput,
}

/// A returned status of -1 describes an unmodified legacy row. The allocated v10 bytes
/// are included, as in the shipped function.
pub fn legacy_params(version: i32, old: &[u8]) -> Result<Migration, MigrationError> {
    let (size, text) = match version {
        2 => (148, 52),
        3 => (300, 128),
        4 | 5 => (304, 128),
        6 | 7 => (316, 128),
        8 => (332, 128),
        9 => (336, 128),
        _ => return Err(MigrationError::UnsupportedVersion),
    };
    let old = old.get(..size).ok_or(MigrationError::ShortInput)?;
    let mut bytes = LensParams::default().to_bytes();
    let mut status = 0;
    if version < 6 {
        let flags =
            Corrections::from_lensfun(lx_lensfun::ModifyFlags::from_bits(i32_at(old, 0) as u32));
        set_word(&mut bytes, 4, flags.bits() as i32);
        bytes[8..32].copy_from_slice(&old[4..28]);
        set_word(&mut bytes, 32, geometry(i32_at(old, 28)) as i32);
        let override_offset = 32 + 2 * text;
        bytes[292..304].copy_from_slice(&old[override_offset..override_offset + 12]);
        if version == 2 {
            let red = i32_at(&bytes, 296);
            let blue = i32_at(&bytes, 300);
            set_word(&mut bytes, 296, blue);
            set_word(&mut bytes, 300, red);
        }
        set_word(&mut bytes, 324, 1);
        let modified = if version < 4 { 1 } else { i32_at(old, 300) };
        set_word(&mut bytes, 332, modified);
        if modified == 0 {
            status = -1;
        }
        c_string_copy(&mut bytes[36..164], &old[32..32 + text]);
        c_string_copy(&mut bytes[164..292], &old[32 + text..override_offset]);
    } else if version == 9 {
        bytes[..size].copy_from_slice(old);
    } else {
        bytes[..36].copy_from_slice(&old[..36]);
        c_string_copy(&mut bytes[36..164], &old[36..164]);
        c_string_copy(&mut bytes[164..292], &old[164..292]);
        bytes[292..312].copy_from_slice(&old[292..312]);
        if version < 8 {
            set_word(&mut bytes, 324, i32::from(i32_at(old, 0) != 0));
            if version == 6 {
                let modified = i32_at(old, 312);
                set_word(&mut bytes, 332, modified);
                if modified == 0 {
                    status = -1;
                }
            } else {
                bytes[320..324].copy_from_slice(&old[312..316]);
            }
        } else {
            bytes[312..324].copy_from_slice(&old[312..324]);
            bytes[328..332].copy_from_slice(&old[328..332]);
        }
    }
    Ok(Migration {
        status,
        version: MODULE_VERSION,
        bytes,
    })
}

fn c_string_copy(destination: &mut [u8], source: &[u8]) {
    let end = source
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(source.len())
        .min(destination.len() - 1);
    destination[..end].copy_from_slice(&source[..end]);
}

fn i32_at(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_word(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn geometry(id: i32) -> LensType {
    match id {
        1 => LensType::Rectilinear,
        2 => LensType::Fisheye,
        3 => LensType::Panoramic,
        4 => LensType::Equirectangular,
        5 => LensType::Orthographic,
        6 => LensType::Stereographic,
        7 => LensType::Equisolid,
        8 => LensType::Thoby,
        _ => LensType::Unknown,
    }
}
