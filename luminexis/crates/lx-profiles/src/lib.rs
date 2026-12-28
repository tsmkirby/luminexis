//! Discover, classify, and store photographer-supplied camera, lens, and look files.
//! Adobe installations and original profile files stay read-only. The crate ships no profile data.

mod camera;
pub use camera::camera_matches;
mod bigtable;
mod dcp;
mod discover;
mod lcp;
mod look;
mod roots;
mod store;
mod xml;

pub use bigtable::{
    BigTable, BigTableError, ENCODING_LINEAR, ENCODING_SRGB, LookTableData, RgbTableData,
    decode_big_table, table_fingerprint,
};
pub use dcp::{
    CameraProfile, DcpError, HueSatMap, LookTable, RgbTable, apply_huesat, apply_look_table,
    parse_dcp, write_synthetic_dcp, identity_matrix,
};
pub use look::apply_amount;
pub use discover::{Discovered, ScanReport, classify_bytes, classify_path, scan_paths, scan_roots};
pub use lcp::{
    CalibrationSample, LcpError, LensProfile, Optical, PerspectiveModel, lens_matches, parse_lcp,
};
pub use look::{
    CubeLut, LookError, LookProfile, RgbTableSpace, bigtable_payloads, parse_cube, parse_look,
};
pub use roots::{installed_roots, macos_roots, windows_roots};
pub use store::{ProfileStore, StoredProfile};
pub use xml::{XmlError, parse_xml};

/// Maximum bytes read from one profile file.
pub const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum HueSat / Look / RGB table samples.
pub const MAX_TABLE_SAMPLES: usize = 360 * 64 * 64 * 3;
/// Maximum 3D LUT edge.
pub const MAX_LUT_EDGE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileKind {
    CameraDcp,
    LensLcp,
    LookXmp,
    Cube,
}

impl ProfileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CameraDcp => "dcp",
            Self::LensLcp => "lcp",
            Self::LookXmp => "look",
            Self::Cube => "cube",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        Some(match value {
            "dcp" => Self::CameraDcp,
            "lcp" => Self::LensLcp,
            "look" => Self::LookXmp,
            "cube" => Self::Cube,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileStatus {
    Ready,
    Missing,
    Unsupported,
    Invalid,
}

impl ProfileStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Missing => "missing",
            Self::Unsupported => "unsupported",
            Self::Invalid => "invalid",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        Some(match value {
            "ready" => Self::Ready,
            "missing" => Self::Missing,
            "unsupported" => Self::Unsupported,
            "invalid" => Self::Invalid,
            _ => return None,
        })
    }
}

/// MD5 of arbitrary bytes, for tests that need the DNG SDK's big-table fingerprint.
pub fn md5_for_tests(data: &[u8]) -> [u8; 16] {
    bigtable::md5::compute(data)
}

pub fn hash_bytes(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

pub fn hex_hash(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}
