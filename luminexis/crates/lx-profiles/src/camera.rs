//! DCP UniqueCameraModel is a whole name, including optional maker prefixes.
fn normalize(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn camera_matches(make: &str, model: &str, wanted: &str) -> bool {
    let data = lx_camdata::CameraData::bundled();
    let id = data.identify(make, model);
    let maker = normalize(&id.maker);
    let raw = normalize(make);
    let maker = maker.strip_suffix("corporation").unwrap_or(&maker);
    let vendor = if maker == "nikon" {
        "nikoncorporation"
    } else {
        ""
    };
    let strip = |s: &str| {
        let mut s = normalize(s);
        for prefix in [vendor, raw.as_str(), maker] {
            if !prefix.is_empty() && s.starts_with(prefix) {
                s.drain(..prefix.len());
            }
        }
        s
    };
    let target = strip(wanted);
    if target.is_empty() {
        return false;
    }
    if [model, &id.model, &id.alias]
        .iter()
        .any(|s| strip(s) == target)
    {
        return true;
    }
    // Regional aliases can be separate RawSpeed rows for the same canonical body.
    data.rawspeed().cameras().any(|row| {
        row.canonical_make == id.maker
            && row.canonical_model == id.model
            && (strip(&row.canonical_alias) == target || strip(&row.model) == target)
    })
}

/// The catalogue keeps "maker model" in one text. Find where the model starts.
pub fn split_camera(full: &str) -> (String, String) {
    let data = lx_camdata::CameraData::bundled();
    let full = full.trim();
    let cuts = || full.match_indices(' ').map(|(i, _)| (full[..i].trim(), full[i..].trim()));
    cuts()
        .find(|(make, model)| !matches!(data.identify(make, model).source, lx_camdata::IdentitySource::Exif))
        .or_else(|| cuts().next())
        .map_or_else(|| (String::new(), full.to_string()), |(make, model)| (make.to_string(), model.to_string()))
}

#[test]
fn camera_text_splits_at_the_model() {
    for (make, model) in [("NIKON CORPORATION", "NIKON D750"), ("Canon", "Canon EOS R5"), ("SONY", "ILCE-7RM3"), ("Maker", "Unknown 1")] {
        assert_eq!(split_camera(&format!("{make} {model}")), (make.to_string(), model.to_string()));
    }
}

#[test]
fn whole_camera_names() {
    assert!(camera_matches(
        "NIKON CORPORATION",
        "NIKON D750",
        "Nikon D750"
    ));
    assert!(camera_matches(
        "NIKON CORPORATION",
        "NIKON D750",
        "NIKON CORPORATION NIKON D750"
    ));
    assert!(camera_matches(
        "Nikon",
        "D750",
        "NIKON CORPORATION NIKON D750"
    ));
    assert!(!camera_matches(
        "NIKON CORPORATION",
        "NIKON D7500",
        "Nikon D750"
    ));
    assert!(!camera_matches("Canon", "Canon EOS R5", "Canon EOS R"));
    assert!(camera_matches(
        "Canon",
        "Canon EOS 600D",
        "Canon EOS Rebel T3i"
    ));
}
