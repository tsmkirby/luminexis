// SPDX-License-Identifier: GPL-3.0-or-later
//! darktable's white-balance preset menu for one camera, as plain data.
//!
//! `temperature.c` builds its combo from the flat `wb_presets.json` array (`_generate_preset_combo`,
//! temperature.c:745-810) and applies a row by writing the file's channel multipliers into the temperature
//! module's four gains (`_preset_tune_callback`, temperature.c:1835-1913). This module reproduces both decisions
//! — which rows the menu has and what gains each row carries — without any UI.
//!
//! Selecting a row never changes the gains' normalisation: darktable copies `wbp->channels` verbatim, and the
//! data file already stores green as 1 for every entry (`wb_presets.c:256-265`). Fine-tune values that the file
//! omits are interpolated by `dt_wb_preset_interpolate` (`wb_presets.c:309-318`).

use crate::white_balance::{CameraPreset, PresetMatch, WhiteBalanceDatabase};
use crate::CameraIdentity;

/// One fine-tune value of a camera preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuTuning {
    pub tuning: i32,
    /// `wb_presets.json` channel multipliers, as the file stores them (green 1).
    pub channels: [f64; 4],
}

/// One row of the menu: a camera preset with every fine-tune value darktable offers for it.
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
    /// The gains darktable writes when this row is selected at `tuning` (`_preset_tune_callback`).
    ///
    /// The source searches the file's rows for an exact tuning first (temperature.c:1842-1858) and otherwise
    /// interpolates the two neighbouring rows (`temperature.c:1861-1896`); `WhiteBalanceDatabase::resolve` is the
    /// same search, and both agree on every row this menu lists.
    pub fn channels(&self, tuning: i32) -> Option<[f64; 4]> {
        self.tunings
            .iter()
            .find(|entry| entry.tuning == tuning)
            .map(|entry| entry.channels)
    }

    /// The gains at the row's default tuning.
    pub fn default_channels(&self) -> Option<[f64; 4]> {
        self.channels(self.default_tuning)
    }

    /// True when darktable shows the fine-tune slider for this row (temperature.c:1898).
    pub fn fine_tuning(&self) -> bool {
        self.tunings.len() > 1
    }
}

/// darktable's camera-preset menu for one camera, in the source's order: every group of equal names in file
/// order, with each group's fine-tune values ascending (temperature.c:752-808).
pub fn menu(database: &WhiteBalanceDatabase, camera: &CameraIdentity<'_>) -> Vec<MenuRow> {
    let presets = database.presets(camera);
    database
        .camera_menu(camera)
        .into_iter()
        .filter_map(|group| row(database, camera, presets, &group))
        .collect()
}

fn row(
    database: &WhiteBalanceDatabase,
    camera: &CameraIdentity<'_>,
    presets: &[crate::white_balance::Preset],
    group: &CameraPreset,
) -> Option<MenuRow> {
    let mut tunings = Vec::new();
    if group.fine_tuning {
        // darktable's slider spans the group's first and last tuning and resolves every value in between, so the
        // menu offers the same set: the file's own rows plus the interpolated gaps.
        for tuning in group.min_tuning..=group.max_tuning {
            let PresetMatch { channels, .. } = database.resolve(camera, &group.name, tuning)?;
            tunings.push(MenuTuning { tuning, channels });
        }
    } else {
        // `min_ft_pos == max_ft_pos`: the group is one row (temperature.c:1898).
        let entry = presets.get(group.first)?;
        tunings.push(MenuTuning { tuning: entry.tuning, channels: entry.channels });
    }
    Some(MenuRow {
        name: group.name.clone(),
        label: group.label.clone(),
        default_tuning: group.no_tuning,
        tunings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CameraData;

    #[test]
    fn d750_menu_matches_darktables_groups() {
        let database = WhiteBalanceDatabase::bundled();
        let camera = CameraData::bundled().identify("NIKON CORPORATION", "NIKON D750");
        let rows = menu(&database, &camera);
        assert_eq!(rows.len(), 16);
        assert_eq!(rows[0].label, "Direct Sunlight");
        assert_eq!(rows[0].name, "direct sunlight");
        assert_eq!(rows[0].default_tuning, 0);
        assert_eq!(rows[0].tunings.len(), 25);
        assert_eq!(rows[0].tunings.first().unwrap().tuning, -12);
        assert_eq!(rows[0].tunings.last().unwrap().tuning, 12);
        assert_eq!(rows[0].default_channels().unwrap(), [1.949219, 1.0, 1.34375, 0.0]);
        assert!(rows[0].fine_tuning());
        assert!(!rows[12].fine_tuning());
        assert_eq!(rows[12].label, "2700K");
        assert_eq!(rows[12].default_channels().unwrap()[0], 1.15625);
    }

    #[test]
    fn canon_r6_menu_is_six_untuned_rows() {
        let database = WhiteBalanceDatabase::bundled();
        let camera = CameraData::bundled().identify("Canon", "Canon EOS R6");
        let rows = menu(&database, &camera);
        assert_eq!(rows.len(), 6);
        assert!(rows.iter().all(|row| !row.fine_tuning() && row.tunings.len() == 1));
        assert_eq!(rows[0].label, "Daylight");
        assert_eq!(rows[0].default_channels().unwrap(), [1.868164, 1.0, 1.535156, 0.0]);
    }

    #[test]
    fn a_fine_tunable_row_offers_every_value_in_its_range() {
        let database = WhiteBalanceDatabase::bundled();
        let camera = CameraData::bundled().identify("NIKON CORPORATION", "NIKON Z 6_2");
        let rows = menu(&database, &camera);
        let sunlight = rows.iter().find(|row| row.name == "direct sunlight").unwrap();
        assert_eq!(sunlight.tunings.len(), 13);
        assert_eq!(sunlight.tunings.iter().map(|t| t.tuning).collect::<Vec<_>>(), (-6..=6).collect::<Vec<_>>());
        assert!(sunlight.channels(0).is_some());
        assert!(sunlight.channels(7).is_none());
    }

    #[test]
    fn an_unlisted_camera_has_no_rows() {
        let database = WhiteBalanceDatabase::bundled();
        let camera = CameraData::bundled().identify("SONY", "ILCE-7RM5");
        assert!(menu(&database, &camera).is_empty());
    }
}
