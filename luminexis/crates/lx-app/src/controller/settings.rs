use crate::photo::TouchSample;
use std::{fs, io, path::{Path, PathBuf}};

pub(super) fn user_path(config: &Path) -> PathBuf {
    if std::env::var_os("LX_DATA").is_none() {
        if let Some(root) = crate::portable_root() {
            return root.join("data").join("touch-sample");
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("LUMINEXIS").join("touch-sample");
        }
    }
    config.join("touch-sample")
}

pub(super) fn load(path: &Path) -> TouchSample {
    fs::read_to_string(path).ok()
        .and_then(|s| TouchSample::from_size(s.trim().parse().ok()?))
        .unwrap_or_default()
}

pub(super) fn save(path: &Path, sample: TouchSample) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pending = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&pending, format!("{}\n", sample.size()))?;
    fs::rename(pending, path)
}

#[test]
fn touch_sample_persists_and_missing_settings_default_to_three() {
    let dir = crate::test_support::scratch("touch-sample-");
    let path = dir.path().join("touch-sample");
    assert_eq!(load(&path), TouchSample::Three);
    for sample in [TouchSample::Pixel, TouchSample::Five, TouchSample::Ten, TouchSample::Three] {
        save(&path, sample).unwrap();
        assert_eq!(load(&path), sample);
    }
}

pub(super) const PANELS: [&str; 11] = [
    "Profile",
    "Light",
    "Colour",
    "Rendering",
    "Detail",
    "Lens",
    "Optics",
    "Tone Curve",
    "Noise",
    "Colour Calibration",
    "Effects",
];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PanelSettings {
    pub order: Vec<usize>,
    pub open: [bool; PANELS.len()],
}

impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            order: vec![0, 1, 7, 2, 9, 3, 4, 8, 10, 5, 6],
            open: [true, true, false, false, false, false, false, false, false, false, false],
        }
    }
}

impl PanelSettings {
    fn parse(text: &str) -> Self {
        let mut result = Self::default();
        result.order.clear();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let Some(id) = PANELS.iter().position(|&panel| panel == name) else { continue };
            if result.order.contains(&id) { continue; }
            result.order.push(id);
            match value {
                "open" => result.open[id] = true,
                "closed" => result.open[id] = false,
                _ => {}
            }
        }
        for id in 0..7 {
            if !result.order.contains(&id) { result.order.push(id); }
        }
        if !result.order.contains(&7) {
            let light = result.order.iter().position(|&id| id == 1).unwrap();
            result.order.insert(light + 1, 7);
        }
        if !result.order.contains(&8) {
            let detail = result.order.iter().position(|&id| id == 4).unwrap();
            result.order.insert(detail + 1, 8);
        }
        if !result.order.contains(&10) {
            let noise = result.order.iter().position(|&id| id == 8).unwrap();
            result.order.insert(noise + 1, 10);
        }
        if !result.order.contains(&9) {
            let colour = result.order.iter().position(|&id| id == 2).unwrap();
            result.order.insert(colour + 1, 9);
        }
        result
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        let pending = path.with_extension(format!("{}.tmp", std::process::id()));
        let text: String = self.order.iter().map(|&id| {
            format!("{}={}\n", PANELS[id], if self.open[id] { "open" } else { "closed" })
        }).collect();
        fs::write(&pending, text)?;
        fs::rename(pending, path)
    }

    pub fn from_ui(ui: &crate::MainWindow) -> Self {
        use slint::Model;
        let ranks = ui.get_panel_ranks();
        let mut order: Vec<_> = (0..PANELS.len()).collect();
        order.sort_by_key(|&id| ranks.row_data(id).unwrap_or(id as i32));
        Self {
            order,
            open: [
                ui.get_profile_open(),
                ui.get_light_open(),
                ui.get_colour_open(),
                ui.get_rendering_open(),
                ui.get_detail_open(),
                ui.get_lens_open(),
                ui.get_optics_open(),
                ui.get_curve_open(),
                ui.get_noise_open(),
                ui.get_calibration_open(),
                ui.get_effects_open(),
            ],
        }
    }

    pub fn apply_order(&self, ui: &crate::MainWindow) {
        let mut ranks = vec![0; PANELS.len()];
        for (rank, &id) in self.order.iter().enumerate() { ranks[id] = rank as i32; }
        ui.set_panel_ranks(slint::ModelRc::new(slint::VecModel::from(ranks)));
    }

    pub fn restore(&self, ui: &crate::MainWindow) {
        self.apply_order(ui);
        ui.set_profile_open(self.open[0]);
        ui.set_light_open(self.open[1]);
        ui.set_colour_open(self.open[2]);
        ui.set_rendering_open(self.open[3]);
        ui.set_detail_open(self.open[4]);
        ui.set_lens_open(self.open[5]);
        ui.set_optics_open(self.open[6]);
        ui.set_curve_open(self.open[7]);
        ui.set_noise_open(self.open[8]);
        ui.set_calibration_open(self.open[9]);
        ui.set_effects_open(self.open[10]);
    }

    pub fn move_to(&mut self, id: usize, rank: usize) {
        if let Some(old) = self.order.iter().position(|&panel| panel == id) {
            self.order.remove(old);
            self.order.insert(rank.min(self.order.len()), id);
        }
    }
}

#[test]
fn panel_settings_migrate_and_round_trip() {
    let mut settings = PanelSettings::parse(
        "Optics=closed\nRemoved=open\nColour=closed\nOptics=open\nProfile=closed\n",
    );
    assert_eq!(settings.order, [6, 2, 9, 0, 1, 7, 3, 4, 8, 10, 5]);
    assert_eq!(settings.open, [false, true, false, false, false, false, false, false, false, false, false]);
    settings.move_to(3, 0);
    assert_eq!(settings.order, [3, 6, 2, 9, 0, 1, 7, 4, 8, 10, 5]);
    let parent = crate::data_dir();
    fs::create_dir_all(&parent).unwrap();
    let dir = tempfile::tempdir_in(parent).unwrap();
    let path = dir.path().join("panels");
    settings.save(&path).unwrap();
    assert_eq!(PanelSettings::load(&path), settings);
    let defaults = PanelSettings::default();
    defaults.save(&path).unwrap();
    assert_eq!(PanelSettings::load(&path), defaults);
}

pub(super) fn load_loupe(path: &Path) -> u32 {
    load_size(path, &crate::loupe::SIZES, crate::loupe::DEFAULT_SIZE)
}

pub(super) const NAVIGATOR_SIZES: [u32; 4] = [152, 188, 224, 260];

pub(super) fn load_navigator(path: &Path) -> u32 {
    load_size(path, &NAVIGATOR_SIZES, 188)
}

pub(super) fn load_navigator_mode(path: &Path) -> u32 {
    load_size(path, &[0, 1, 2], 0)
}

fn load_size(path: &Path, choices: &[u32], default: u32) -> u32 {
    fs::read_to_string(path).ok().and_then(|v| v.trim().parse().ok())
        .filter(|v| choices.contains(v)).unwrap_or(default)
}

pub(super) fn save_size(path: &Path, size: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let pending = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&pending, format!("{size}\n"))?;
    fs::rename(pending, path)
}

#[test]
fn loupe_size_persists() {
    let parent = crate::data_dir();
    fs::create_dir_all(&parent).unwrap();
    let dir = tempfile::tempdir_in(parent).unwrap();
    let path = dir.path().join("loupe-size");
    assert_eq!(load_loupe(&path), 640);
    for size in crate::loupe::SIZES {
        save_size(&path, size).unwrap();
        assert_eq!(load_loupe(&path), size);
    }
}

#[test]
fn navigator_size_persists_and_invalid_values_default() {
    let parent = crate::data_dir();
    fs::create_dir_all(&parent).unwrap();
    let dir = tempfile::tempdir_in(parent).unwrap();
    let path = dir.path().join("navigator-size");
    assert_eq!(load_navigator(&path), 188);
    for size in NAVIGATOR_SIZES {
        save_size(&path, size).unwrap();
        assert_eq!(load_navigator(&path), size);
    }
    save_size(&path, 640).unwrap();
    assert_eq!(load_navigator(&path), 188);
    fs::write(&path, "invalid\n").unwrap();
    assert_eq!(load_navigator(&path), 188);
}
