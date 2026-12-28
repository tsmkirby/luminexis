use std::{collections::BTreeMap, sync::LazyLock};

use lx_camdata::profiles::{ExifColorSpace, ImageProfile, RasterProfile};
use lx_camdata::{CameraIdentity, IdentitySource, Matrix3, Matrix4, WhiteBalanceDatabase};
use lx_op_channelmixerrgb::{
    CameraImage, Params, check_if_close_to_daylight, find_temperature_from_raw_coeffs,
};
use regex::{Regex, RegexBuilder};

use crate::{HistoryError, Instance, Module, ModuleDefaults, Result, Workflow, modules};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WhiteBalance {
    pub coefficients: [f32; 4],
    pub preset: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromaticAdaptation {
    pub illuminant: i32,
    pub adaptation: i32,
    pub x: f32,
    pub y: f32,
    pub temperature: f32,
}

/// Lensfun results supplied by the native lens/database service when it finds a camera.
#[derive(Clone, Debug, PartialEq)]
pub struct LensMatch {
    pub lens: String,
    pub crop_factor: f32,
    pub scale: f32,
    pub target_geometry: i32,
}

/// Geometry from a DNG GainMap opcode, before rawprepare tests its applicability.
#[derive(Clone, Copy, Debug)]
pub struct DngGainMap {
    pub plane: u32,
    pub planes: u32,
    pub map_planes: u32,
    pub row_pitch: u32,
    pub col_pitch: u32,
    pub points: [u32; 2],
    pub region: [u32; 4],
    pub spacing: [f64; 2],
    pub origin: [f64; 2],
}

#[derive(Clone, Debug, Default)]
pub struct RawBuffer {
    pub width: u32,
    pub height: u32,
    pub channels: u8,
    pub floating_point: bool,
    pub hdr_flag: bool,
    pub gain_maps: Vec<DngGainMap>,
}

impl RawBuffer {
    fn normalized(&self, white_point: u32) -> bool {
        if self.hdr_flag {
            matches!(white_point, 1 | 0x3f800000)
        } else {
            self.channels == 1 && self.floating_point
        }
    }

    // rawprepare.c:_check_gain_maps requires one matching full-image map per CFA position.
    fn has_gain_maps(&self) -> bool {
        let [first, _, _, _] = self.gain_maps.as_slice() else {
            return false;
        };
        let mut filters = 0;
        self.gain_maps.iter().all(|map| {
            let [top, left, bottom, right] = map.region;
            if map.plane != 0
                || map.planes != 1
                || map.map_planes != 1
                || map.row_pitch != 2
                || map.col_pitch != 2
                || map.points.iter().any(|&n| n < 2)
                || top > 1
                || left > 1
                || bottom != self.height
                || right != self.width
                || map.points != first.points
                || map.spacing != first.spacing
                || map.origin != first.origin
            {
                return false;
            }
            let filter = 1 << (2 * top + left);
            let fresh = filters & filter == 0;
            filters |= filter;
            fresh
        })
    }
}

/// Metadata and upstream camera/profile decisions supplied by the image loader.
#[derive(Clone, Debug, Default)]
pub struct ImageMetadata {
    pub make: String,
    pub model: String,
    pub camera_make: String,
    pub camera_model: String,
    pub camera_alias: String,
    pub lens: String,
    pub iso: f32,
    pub exposure: f32,
    pub aperture: f32,
    pub focal_length: f32,
    pub exif_crop_factor: f32,
    /// The same factor from the pixel density of the sensor, 0 when unknown.
    /// Canon files have no 35 mm equivalent. Stock defaults do not use it.
    pub focal_plane_factor: f32,
    pub exposure_bias: f32,
    pub highlight_preservation_ev: f32,
    pub focus_distance: f32,
    pub raw_prepare: bool,
    pub raw: bool,
    pub hdr: bool,
    pub matrix_correction: bool,
    pub monochrome: bool,
    pub monochrome_sensor: bool,
    pub monochrome_for_presets: bool,
    pub mono_sraw: bool,
    pub four_bayer: bool,
    pub filters: u32,
    pub crop_ltrb: [i32; 4],
    pub sensor_black_levels: [u16; 4],
    pub sensor_white_point: u32,
    pub embedded_gain_maps: bool,
    pub normalized_raw: bool,
    pub raw_buffer: Option<RawBuffer>,
    pub fuji_rotation: u32,
    /// A profile type resolved from embedded ICC/CICP or EXIF before colorin's fallback.
    pub input_profile_type: Option<i32>,
    pub raster_profile: RasterProfile,
    pub exif_colorspace: ExifColorSpace,
    pub ldr: bool,
    pub embedded_d65_matrix: bool,
    pub embedded_camera_matrix: Option<Matrix3>,
    pub standard_camera_matrix: Option<Matrix4>,
    pub orientation: i32,
    pub user_crop_tlbr: Option<[f32; 4]>,
    pub camera_white_balance: Option<[f32; 4]>,
    /// Unnormalized camera multipliers from the D65 matrix calculation.
    pub daylight_multipliers: Option<[f64; 4]>,
    /// Enable darktable's optional camera-specific base curve defaults.
    pub camera_basecurve: bool,
    pub embedded_lens_correction: bool,
    pub lens_match: Option<LensMatch>,
    pub white_balance: Option<WhiteBalance>,
    pub chromatic_adaptation: Option<ChromaticAdaptation>,
    /// Priority of the Color Calibration instance registered as the CAT owner.
    pub cat_owner: Option<i32>,
    /// An enabled Color Calibration row was already present at develop load.
    pub temperature_has_cat: bool,
    /// Processed dimensions stored in the library, used to repair legacy crops.
    pub processed_size: Option<[i32; 2]>,
    /// File paths of ICC profiles accepted by the color service as working RGB spaces.
    pub working_icc_profiles: Vec<String>,
}

/// Version-checked extended defaults for modules resolved by the camera/profile service.
pub type DefaultOverrides = BTreeMap<Instance, (i32, ModuleDefaults)>;

pub fn resolve_defaults(
    id: &Instance,
    image: &ImageMetadata,
    workflow: Workflow,
    overrides: &DefaultOverrides,
) -> Result<ModuleDefaults> {
    let module = modules()
        .get(id.operation.as_str())
        .ok_or_else(|| HistoryError::UnknownModule(id.operation.clone()))?;
    if let Some((version, state)) = overrides.get(id) {
        if *version != module.version
            || state.params.len() != module.params_size()
            || state.blend.len() != crate::BLEND_SIZE
        {
            return Err(HistoryError::InvalidBlob);
        }
        return Ok(state.clone());
    }
    Ok(native_defaults(module, id.priority, image, workflow))
}

fn word(params: &mut [u8], offset: usize, word: u32) {
    params[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
}

fn fixed_string(slot: &mut [u8], value: &str) {
    slot.fill(0);
    let length = (slot.len() - 1).min(value.len());
    slot[..length].copy_from_slice(&value.as_bytes()[..length]);
}

static NOISE_PROFILES: LazyLock<lx_op_denoiseprofile::ProfileDatabase> =
    LazyLock::new(lx_op_denoiseprofile::ProfileDatabase::shipped);

pub(crate) fn noise_camera(image: &ImageMetadata) -> lx_op_denoiseprofile::Camera<'_> {
    lx_op_denoiseprofile::Camera {
        maker: &image.camera_make,
        model: &image.camera_model,
        iso: image.iso,
        highlight_preservation_ev: image.highlight_preservation_ev,
    }
}

pub(crate) fn noise_defaults(image: &ImageMetadata) -> lx_op_denoiseprofile::Params {
    lx_op_denoiseprofile::Params::for_image(Some(&NOISE_PROFILES), noise_camera(image))
}

impl ImageMetadata {
    pub fn noise_description(&self) -> String {
        if !self.raw { return "Noise reduction requires a RAW photo".into(); }
        if noise_defaults(self).coefficients.a[0] != -1. {
            return "No profile, using generic".into();
        }
        let make = self.camera_make.trim();
        let model = self.camera_model.trim();
        let name = if model.to_lowercase().starts_with(&make.to_lowercase()) {
            model.to_owned()
        } else { format!("{make} {model}") };
        format!("{name} at ISO {:.0}", self.iso)
    }
}

pub(crate) fn uncompensated_noise_profile(
    image: &ImageMetadata,
) -> lx_op_denoiseprofile::Coefficients {
    NOISE_PROFILES
        .resolve(noise_camera(image), false)
        .coefficients
}

fn temperature(image: &ImageMetadata, workflow: Workflow) -> Option<WhiteBalance> {
    if image.white_balance.is_some() {
        return image.white_balance;
    }
    if !image.matrix_correction || image.monochrome_sensor {
        return None;
    }
    let count = if image.four_bayer { 4 } else { 3 };
    let valid_camera = image
        .camera_white_balance
        .filter(|wb| wb[..count].iter().all(|value| value.is_normal()));
    let normalize = |[r, g, b, fourth]: [f64; 4]| [r / g, 1.0, b / g, fourth / g];
    let daylight = image
        .daylight_multipliers
        .or_else(|| {
            lx_camdata::daylight_multipliers(
                image.standard_camera_matrix,
                image.embedded_camera_matrix,
            )
        })
        .map(normalize);
    let next = valid_camera.map(|wb| wb.map(f64::from)).or(daylight);
    let values = if let Some(values) = next {
        values
    } else if let Some(preset) = WB_PRESETS.first(&CameraIdentity {
        maker: (&*image.camera_make).into(),
        model: (&*image.camera_model).into(),
        alias: (&*image.camera_alias).into(),
        source: IdentitySource::Exif,
    }) {
        let [r, g, b, _] = preset.channels;
        [r, g, b, 0.0]
    } else {
        [2.0, 1.0, 1.5, 1.0]
    };
    let preset = if (workflow == Workflow::SceneReferred || image.temperature_has_cat)
        && daylight.is_some()
    {
        4
    } else {
        0
    };
    Some(WhiteBalance {
        coefficients: normalize(values).map(|value| value as f32),
        preset,
    })
}

static WB_PRESETS: LazyLock<WhiteBalanceDatabase> = LazyLock::new(WhiteBalanceDatabase::bundled);

fn camera_adaptation(image: &ImageMetadata) -> Option<ChromaticAdaptation> {
    if image.chromatic_adaptation.is_some() || !image.matrix_correction {
        return image.chromatic_adaptation;
    }
    let camera = CameraImage {
        wb_coeffs: image.camera_white_balance.unwrap_or([f32::NAN; 4]),
        adobe_xyz_to_cam: std::array::from_fn(|row| {
            let matrix = image.standard_camera_matrix.unwrap_or([f32::NAN; 12]);
            std::array::from_fn(|column| matrix[row * 3 + column])
        }),
        d65_color_matrix: image.embedded_camera_matrix.unwrap_or([f32::NAN; 9]),
        four_bayer: image.four_bayer,
        matrix_correction_supported: true,
    };
    // Reload runs with unity live WB, so _get_white_balance_coeff supplies unity.
    let baseline = Params::default();
    let (x, y) =
        find_temperature_from_raw_coeffs(&camera, None).unwrap_or((baseline.x, baseline.y));
    let (temperature, illuminant, adaptation) = check_if_close_to_daylight(x, y);
    Some(ChromaticAdaptation {
        illuminant: illuminant as i32,
        adaptation: adaptation as i32,
        x,
        y,
        temperature,
    })
}

struct BaseCurve {
    camera: bool,
    initial: bool,
    model: Option<Regex>,
    make: Option<Regex>,
    params: Vec<u8>,
}

static BASE_CURVES: LazyLock<Vec<BaseCurve>> = LazyLock::new(|| {
    // basecurve.c:_match replaces SQL markers with regex operators, and anchors
    // the regex at the start. Patterns beginning with '%' compile to invalid
    // regexes in GLib and therefore never match.
    let compile = |pattern: &str| {
        RegexBuilder::new(&format!(
            "^(?:{})",
            pattern.replace('%', "*").replace('_', ".")
        ))
        .case_insensitive(true)
        .build()
        .ok()
    };
    include_str!("../data/basecurves.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let columns: Vec<_> = line.split('\t').collect();
            BaseCurve {
                camera: columns[0] == "basecurve_camera_presets",
                initial: columns[1] == "0",
                make: compile(columns[3]),
                model: compile(columns[4]),
                params: crate::registry::decode_sparse(columns[5]),
            }
        })
        .collect()
});

fn base_curve(image: &ImageMetadata, priority: i32) -> Option<&'static [u8]> {
    if priority > 0 {
        return BASE_CURVES
            .iter()
            .find(|curve| !curve.camera && curve.initial)
            .map(|curve| curve.params.as_slice());
    }
    let matches = |curve: &&BaseCurve| {
        if curve.initial {
            return false;
        }
        let (Some(model), Some(make)) = (&curve.model, &curve.make) else {
            return false;
        };
        (model.is_match(&image.model) && make.is_match(&image.make))
            || (model.is_match(&image.camera_alias) && make.is_match(&image.camera_make))
    };
    let camera = image
        .camera_basecurve
        .then(|| {
            BASE_CURVES
                .iter()
                .rev()
                .filter(|curve| curve.camera)
                .find(matches)
        })
        .flatten();
    camera
        .or_else(|| {
            BASE_CURVES
                .iter()
                .rev()
                .filter(|curve| !curve.camera)
                .find(matches)
        })
        .map(|curve| curve.params.as_slice())
}

fn native_defaults(
    module: &Module,
    priority: i32,
    image: &ImageMetadata,
    workflow: Workflow,
) -> ModuleDefaults {
    let mut defaults = module.baseline.clone();
    let p = &mut defaults.params;
    match module.operation {
        "rawprepare" => {
            let normalized = image
                .raw_buffer
                .as_ref()
                .map_or(image.normalized_raw, |buffer| {
                    buffer.normalized(image.sensor_white_point)
                });
            defaults.enabled = image.raw_prepare && !normalized;
            for (i, value) in image.crop_ltrb.iter().enumerate() {
                word(p, 4 * i, *value as u32);
            }
            for (i, value) in image.sensor_black_levels.iter().enumerate() {
                p[16 + 2 * i..18 + 2 * i].copy_from_slice(&value.to_le_bytes());
            }
            p[24..26].copy_from_slice(&(image.sensor_white_point as u16).to_le_bytes());
            let gain_maps = image
                .raw_buffer
                .as_ref()
                .map_or(image.embedded_gain_maps, RawBuffer::has_gain_maps);
            word(p, 28, u32::from(gain_maps));
        }
        "demosaic" => {
            defaults.enabled = image.raw || image.mono_sraw;
            let method: u32 = if image.monochrome {
                if image.mono_sraw { 7 } else { 3 }
            } else if image.filters == 9 {
                1025
            } else if image.four_bayer {
                2
            } else {
                5
            };
            word(p, 12, method);
            let threshold: f32 = if image.sensor_white_point > 4096 {
                0.4_f32 - 0.07_f32
            } else {
                0.4
            };
            let iso = if image.iso.is_nan() {
                100.0
            } else {
                image.iso.clamp(100.0, 1000.0)
            };
            let factor = (600.0 - iso) / 100.0;
            word(p, 28, (threshold - 0.012 * factor).to_bits());
        }
        "highlights" => {
            defaults.enabled = image.raw_prepare && !image.monochrome;
            defaults.hide_enable_button = image.monochrome;
            word(
                p,
                0,
                if image.raw_prepare && !image.four_bayer {
                    5_u32
                } else {
                    0
                },
            );
        }
        "rotatepixels" => {
            defaults.enabled = image.fuji_rotation != 0;
            word(p, 4, image.fuji_rotation);
        }
        "temperature" => {
            defaults.enabled = image.matrix_correction && !image.monochrome_sensor;
            defaults.hide_enable_button = image.monochrome_sensor;
            if let Some(wb) = temperature(image, workflow) {
                for (i, value) in wb.coefficients.iter().enumerate() {
                    word(p, i * 4, value.to_bits());
                }
                word(p, 16, wb.preset as u32);
            }
        }
        "channelmixerrgb"
            if image.monochrome || image.cat_owner.is_some_and(|owner| owner != priority) =>
        {
            word(p, 120, 0_u32);
            word(p, 132, 4_u32);
        }
        "channelmixerrgb" => {
            if let Some(cat) = camera_adaptation(image) {
                word(p, 120, cat.illuminant as u32);
                word(p, 132, cat.adaptation as u32);
                word(p, 136, cat.x.to_bits());
                word(p, 140, cat.y.to_bits());
                word(p, 144, cat.temperature.to_bits());
            }
        }
        "exposure" => {
            let scene_raw =
                image.raw_prepare && workflow == Workflow::SceneReferred && priority == 0;
            if scene_raw && !image.monochrome {
                word(p, 4, (-1.0_f32 / 4096.0).to_bits());
                word(p, 8, 0.7_f32.to_bits());
            }
            word(p, 20, u32::from(scene_raw));
        }
        "colorin" => {
            let profile = image.input_profile_type.unwrap_or_else(|| {
                let input = ImageProfile {
                    raster: image.raster_profile,
                    exif: image.exif_colorspace,
                    four_bayer: image.four_bayer,
                    monochrome: image.monochrome,
                    ldr: image.ldr,
                    raw: image.matrix_correction,
                    hdr: image.hdr,
                    embedded_matrix: image
                        .embedded_camera_matrix
                        .or_else(|| image.embedded_d65_matrix.then_some([0.0; 9])),
                    standard_matrix: image.standard_camera_matrix,
                };
                input.default_kind() as i32
            });
            word(p, 0, profile as u32);
        }
        "ashift" => {
            if image.focal_length > 0.0 && image.focal_length <= 1_000_000.0 {
                word(p, 16, image.focal_length.to_bits());
            }
            if image.exif_crop_factor > 0.0 && image.exif_crop_factor <= 1000.0 {
                word(p, 20, image.exif_crop_factor.to_bits());
            }
        }
        "basecurve" => {
            if let Some(params) = base_curve(image, priority) {
                p.copy_from_slice(params);
            }
        }
        "denoiseprofile" => {
            let profile = noise_defaults(image);
            p.copy_from_slice(&profile.to_history());
        }
        "lens" => {
            let cut = [image.lens.find(" or "), image.lens.find(" (")]
                .into_iter()
                .flatten()
                .min()
                .filter(|&i| i > 0)
                .unwrap_or(image.lens.len());
            let distance = if image.focus_distance == 0.0 {
                1000.0_f32
            } else {
                image.focus_distance
            };
            let (lens, crop, scale, target) = image.lens_match.as_ref().map_or(
                (&image.lens[..cut], image.exif_crop_factor, 1.0_f32, 1),
                |found| {
                    (
                        found.lens.as_str(),
                        found.crop_factor,
                        found.scale,
                        found.target_geometry,
                    )
                },
            );
            word(p, 4, if image.monochrome { 6 } else { 7 });
            word(p, 12, scale.to_bits());
            word(p, 16, crop.to_bits());
            word(p, 20, image.focal_length.to_bits());
            word(p, 24, image.aperture.to_bits());
            word(p, 28, distance.to_bits());
            word(p, 32, target as u32);
            fixed_string(&mut p[36..164], &image.model);
            fixed_string(&mut p[164..292], lens);
            if image.embedded_lens_correction {
                word(p, 0, 0);
                word(p, 324, 1);
                word(p, 328, 1.0_f32.to_bits());
            }
        }
        "crop" | "clipping" => {
            if let Some([top, left, bottom, right]) = image.user_crop_tlbr {
                let offset = if module.operation == "crop" { 0 } else { 4 };
                for (i, value) in [left, top, right, bottom].into_iter().enumerate() {
                    word(p, offset + 4 * i, value.to_bits());
                }
            }
        }
        "filmicrgb" if image.matrix_correction && workflow == Workflow::SceneReferred => {
            let exposure = 0.7_f32 - image.exposure_bias;
            let black = -8.0 + 0.5 * exposure;
            let white = 4.0 + 0.8 * exposure;
            let power =
                ((18.45_f32 / 100.0).ln() / (-black / (white - black)).ln()).clamp(1.0, 10.0);
            word(p, 4, black.to_bits());
            word(p, 8, white.to_bits());
            word(p, 48, power.to_bits());
        }
        "hotpixels" | "rawdenoise" => defaults.hide_enable_button = !image.raw,
        "cacorrect" => {
            defaults.hide_enable_button = !image.raw || image.filters == 9 || image.four_bayer
        }
        _ => {}
    }
    defaults
}
