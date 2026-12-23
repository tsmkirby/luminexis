//! The white-balance preset menu for a loaded RAW, from the bundled camera data.
//!
//! darktable builds this menu from `wb_presets.json` for the image's maker/model (`temperature.c:745-810`) and
//! offers "camera reference" only when the camera matrix yields daylight multipliers
//! (`_calculate_bogus_daylight_wb`, temperature.c:1382-1409). Both inputs live here, next to the decoder that
//! supplies them; the semantic layer converts this plain data into its own preset type.

use lx_camdata::white_balance::WhiteBalanceDatabase;
use lx_camdata::{CameraData, CameraIdentity, daylight_multipliers};
use lx_op_channelmixerrgb::{CameraImage, find_temperature_from_raw_coeffs};

use crate::raw_input::RawSource;

/// One fine-tune value of a camera preset: the gains darktable writes and the white point they denote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuTuning {
    pub tuning: i32,
    /// `wb_presets.json` channel multipliers, green 1 (`wb_presets.c:256-265`).
    pub gains: [f64; 4],
    /// Chromaticity this preset denotes, for a Temp/Tint shift.
    pub xy: (f64, f64),
}

/// One menu row: a camera preset with every fine-tune value darktable offers for it.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    /// The name darktable matches on (lower-cased, `wb_presets.c:246`).
    pub name: String,
    /// The spelling the data file uses, for the menu.
    pub label: String,
    /// The value darktable's fine-tune slider rests on (`no_ft_pos`, temperature.c:1908).
    pub default_tuning: i32,
    /// Every tuning the row offers, ascending. Exactly one entry when the preset is not fine-tunable.
    pub tunings: Vec<MenuTuning>,
}

impl MenuRow {
    /// The entry darktable applies for the row's default tuning.
    pub fn default_entry(&self) -> Option<&MenuTuning> {
        self.tunings
            .iter()
            .find(|entry| entry.tuning == self.default_tuning)
            .or_else(|| self.tunings.first())
    }

    /// True when darktable shows the fine-tune slider for this row (temperature.c:1898).
    pub fn fine_tuning(&self) -> bool {
        self.tunings.len() > 1
    }
}

/// Everything the semantic layer needs to build darktable's white-balance menu for one image.
#[derive(Clone, Debug, PartialEq)]
pub struct WbMenuData {
    /// "Camera reference" gains, or `None` when the camera has no usable matrix.
    pub reference: Option<[f64; 4]>,
    /// The camera's own rows, in darktable's order.
    pub rows: Vec<MenuRow>,
}

/// darktable's "camera reference" gains: the camera's D65 multipliers, green normalised.
///
/// `temperature.c:1590-1594` records `daylights` in `chroma.D65coeffs`; `reload_defaults` fills it from
/// `_calculate_bogus_daylight_wb`, which is `dt_colorspaces_conversion_matrices_rgb` on the camera matrix
/// (temperature.c:1396-1406). `lx_camdata::daylight_multipliers` is that function's port, and the normalisation
/// is `reload_defaults`' own (`temperature.c:1579-1584`).
///
/// The fourth lane only exists for four-colour sensors. For a three-colour sensor the matrix's fourth row is
/// zero, so the C code's `1 / sum` is infinite and `temperature.c:1601` stores that; nothing reads it, and an
/// infinite gain cannot be saved as JSON, so it is normalised to the loaded value's 0 here.
pub fn camera_reference(source: &RawSource) -> Option<[f64; 4]> {
    let image = &source.metadata;
    if !image.matrix_correction {
        return None;
    }
    let gains = image.daylight_multipliers.or_else(|| {
        daylight_multipliers(image.standard_camera_matrix, image.embedded_camera_matrix)
    })?;
    let green = gains[1];
    if !(green.is_normal() && green > 0.0) {
        return None;
    }
    let fourth = if image.four_bayer && gains[3].is_finite() { gains[3] / green } else { 0.0 };
    Some([gains[0] / green, 1.0, gains[2] / green, fourth])
}

/// The camera identity the menu is built for.
pub fn camera_identity(source: &RawSource) -> CameraIdentity<'_> {
    let image = &source.metadata;
    CameraData::bundled().identify(&image.camera_make, &image.camera_model)
}

/// The white point a set of temperature gains denotes, which is what `channelmixerrgb` adapts away from.
///
/// With a preset selected, `temperature` publishes `wb_coeffs = gains` while `chroma.D65coeffs` stays the camera's
/// daylight, so `_get_white_balance_coeff` hands `find_temperature_from_raw_coeffs` the ratio
/// `D65coeffs / wb_coeffs` (`channelmixerrgb.c:637-644`). When the gains equal the daylight ones that ratio is 1,
/// which is the as-shot white point.
pub fn gains_xy(source: &RawSource, gains: [f64; 4], reference: Option<[f64; 4]>) -> (f64, f64) {
    let image = &source.metadata;
    let camera = CameraImage {
        wb_coeffs: image.camera_white_balance.unwrap_or([f32::NAN; 4]),
        adobe_xyz_to_cam: std::array::from_fn(|row| {
            let matrix = image.standard_camera_matrix.unwrap_or([f32::NAN; 12]);
            std::array::from_fn(|column| matrix[row * 3 + column])
        }),
        d65_color_matrix: image.embedded_camera_matrix.unwrap_or([f32::NAN; 9]),
        four_bayer: image.four_bayer,
        matrix_correction_supported: image.matrix_correction,
    };
    let custom = reference.map(|d65| {
        std::array::from_fn(|k| {
            let wb = gains[k];
            if wb.is_normal() { (d65[k] / wb) as f32 } else { 1.0 }
        })
    });
    find_temperature_from_raw_coeffs(&camera, custom)
        .map(|(x, y)| (f64::from(x), f64::from(y)))
        .unwrap_or(D50_XY)
}

/// D50, the pipeline's own white point (`illuminants.h:249`), used when the camera matrix cannot resolve one.
const D50_XY: (f64, f64) = (0.34567, 0.35850);

/// The whole menu for this image: darktable's camera rows plus the reference gains.
pub fn menu(source: &RawSource) -> WbMenuData {
    let database = WhiteBalanceDatabase::bundled();
    let camera = camera_identity(source);
    let reference = camera_reference(source);
    let rows = lx_camdata::wb_menu::menu(&database, &camera)
        .into_iter()
        .map(|row| {
            let tunings: Vec<MenuTuning> = row
                .tunings
                .iter()
                .map(|entry| MenuTuning {
                    tuning: entry.tuning,
                    gains: entry.channels,
                    xy: gains_xy(source, entry.channels, reference),
                })
                .collect();
            MenuRow { name: row.name, label: row.label, default_tuning: row.default_tuning, tunings }
        })
        .collect();
    WbMenuData { reference, rows }
}
