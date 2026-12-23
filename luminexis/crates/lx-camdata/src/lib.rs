// SPDX-License-Identifier: GPL-3.0-or-later
//! Camera and profile metadata for the pinned darktable 5.6.2 pipeline.

mod matrices;
pub mod profiles;
mod tables;
pub mod wb_menu;
pub mod white_balance;

use std::borrow::Cow;
use std::sync::OnceLock;

use lx_rawspeed::metadata::CameraMetadata;

pub use lx_op_denoiseprofile::{ProfileMatch as NoiseMatch, ProfileSource as NoiseSource};
pub use matrices::{
    DngCalibration, DngIlluminant, Matrix3, Matrix4, canon_libraw_matrix, daylight_multipliers,
    four_color_camera_to_rgb, libraw_adobe_matrix, rawspeed_matrix,
};
pub use white_balance::{
    CameraPreset, FineTuning, Preset, PresetMatch, PresetSource, RecognizedPreset,
    WhiteBalanceDatabase, camera_presets,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentitySource {
    RawSpeed,
    LibRaw,
    Exif,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraIdentity<'a> {
    pub maker: Cow<'a, str>,
    pub model: Cow<'a, str>,
    pub alias: Cow<'a, str>,
    pub source: IdentitySource,
}

impl CameraIdentity<'_> {
    pub fn make_model(&self) -> String {
        format!("{} {}", self.maker, self.model)
    }
}

#[derive(Debug)]
pub struct CameraData {
    cameras: CameraMetadata,
    wb: WhiteBalanceDatabase,
    noise: lx_op_denoiseprofile::ProfileDatabase,
}

impl CameraData {
    pub fn bundled() -> &'static Self {
        static DATA: OnceLock<CameraData> = OnceLock::new();
        DATA.get_or_init(|| Self {
            cameras: CameraMetadata::bundled().expect("invalid bundled RawSpeed database"),
            wb: WhiteBalanceDatabase::bundled(),
            noise: lx_op_denoiseprofile::ProfileDatabase::shipped(),
        })
    }

    pub fn rawspeed(&self) -> &CameraMetadata {
        &self.cameras
    }

    pub fn identify<'a>(&'a self, maker: &'a str, model: &'a str) -> CameraIdentity<'a> {
        let maker = exif_name(maker);
        let model = exif_name(model);
        let (mk, md, alias, source) =
            if let Some(camera) = self.cameras.camera_any_mode(maker, model) {
                (
                    camera.canonical_make.as_str(),
                    camera.canonical_model.as_str(),
                    camera.canonical_alias.as_str(),
                    IdentitySource::RawSpeed,
                )
            } else if let Some(row) = tables::ALIASES
                .iter()
                .find(|r| r[0] == maker && r[1] == model)
            {
                (row[2], row[3], row[4], IdentitySource::LibRaw)
            } else {
                (maker, model, model, IdentitySource::Exif)
            };
        CameraIdentity {
            maker: bounded_name(mk),
            model: bounded_name(md),
            alias: bounded_name(alias),
            source,
        }
    }

    /// Use the decoder's mode-specific identity when it supplies all three names.
    pub fn identify_rawspeed<'a>(
        &'a self,
        maker: &'a str,
        model: &'a str,
        decoded: &'a lx_rawspeed::common::ImageMetadata,
    ) -> CameraIdentity<'a> {
        if decoded.canonical_make.is_empty()
            || decoded.canonical_model.is_empty()
            || decoded.canonical_alias.is_empty()
        {
            return self.identify(maker, model);
        }
        CameraIdentity {
            maker: bounded_name(&decoded.canonical_make),
            model: bounded_name(&decoded.canonical_model),
            alias: bounded_name(&decoded.canonical_alias),
            source: IdentitySource::RawSpeed,
        }
    }

    pub fn white_balance(&self) -> &WhiteBalanceDatabase {
        &self.wb
    }

    pub fn noise(
        &self,
        camera: &CameraIdentity<'_>,
        iso: f32,
        highlight_preservation_ev: Option<f32>,
    ) -> NoiseMatch<'_> {
        self.noise.resolve(
            lx_op_denoiseprofile::Camera {
                maker: &camera.maker,
                model: &camera.model,
                iso,
                highlight_preservation_ev: highlight_preservation_ev.unwrap_or(0.0),
            },
            highlight_preservation_ev.is_some(),
        )
    }
}

fn exif_name(name: &str) -> &str {
    let name = name.split('\0').next().unwrap_or_default();
    let end = name.floor_char_boundary(name.len().min(63));
    name[..end].trim_matches(|character: char| character.is_ascii_whitespace())
}

fn bounded_name(name: &str) -> Cow<'_, str> {
    let bytes = name.as_bytes();
    String::from_utf8_lossy(&bytes[..bytes.len().min(63)])
}

pub mod lens {
    pub use lx_lensfun::{Database, DatabaseSources, LoadError};
    pub use lx_op_lens::embedded::{self, EmbeddedCorrection};
    pub use lx_op_lens::{ImageMetadata, LensCorrection, LensParams, LensfunParams, Method};

    /// Load the installed, system-update and user databases using Lensfun's precedence.
    pub fn load(sources: &DatabaseSources) -> Result<Database, LoadError> {
        let mut database = Database::default();
        database.load(sources)?;
        Ok(database)
    }

    /// Prepare lens correction from the original EXIF camera names, as used by
    /// darktable's lensfun search, and the decoded embedded metadata if present.
    pub fn prepare(
        database: &Database,
        image: ImageMetadata<'_>,
        params: Option<&LensParams>,
        embedded: Option<&EmbeddedCorrection>,
    ) -> (LensParams, LensCorrection) {
        let mut defaults = LensParams::default();
        let mut lensfun = LensfunParams::default();
        lensfun.reload_defaults(database, image);
        defaults.set_camera(&lensfun.camera);
        defaults.set_lens(&lensfun.lens);
        defaults.crop = lensfun.crop;
        defaults.focal = lensfun.focal;
        defaults.aperture = lensfun.aperture;
        defaults.distance = lensfun.distance;
        defaults.scale = lensfun.scale;
        defaults.target_geometry = lensfun.target as i32;
        defaults.modify_flags = lensfun.corrections.bits() as i32;
        if embedded.is_some() {
            defaults.method = Method::EmbeddedMetadata as i32;
            defaults.metadata_version = 1;
            defaults.metadata_scale = 1.0;
        }
        let mut correction = LensCorrection::default();
        let active = params.cloned().unwrap_or_else(|| defaults.clone());
        correction.commit(
            database,
            &active,
            &mut defaults,
            embedded,
            image.processed_size,
            image.monochrome,
        );
        (defaults, correction)
    }
}
