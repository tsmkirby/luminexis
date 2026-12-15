use crate::photo::TouchSample;
use std::{fs, io, path::{Path, PathBuf}};

pub(super) fn user_path(config: &Path) -> PathBuf {
    if std::env::var_os("LX_DATA").is_none() {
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
    let dir = crate::data_dir().join(format!("sample-settings-{}", std::process::id()));
    let path = dir.join("touch-sample");
    assert_eq!(load(&path), TouchSample::Three);
    for sample in [TouchSample::Pixel, TouchSample::Five, TouchSample::Ten, TouchSample::Three] {
        save(&path, sample).unwrap();
        assert_eq!(load(&path), sample);
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
