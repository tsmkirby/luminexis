use lx_library::Catalogue;
use lx_profiles::{CameraProfile, identity_matrix, write_synthetic_dcp};
use std::fs;

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn dcp(name: &str) -> Vec<u8> {
    write_synthetic_dcp(&CameraProfile {
        unique_camera_model: "SyntheticCam".into(),
        name: name.into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: identity_matrix(),
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: None,
        look: None,
        tone_curve: None,
        baseline_exposure_offset: 0.0,
    })
}

#[test]
fn import_dedupes_and_keeps_originals_read_only() {
    let temp = test_support::scratch("profile-import-");
    let source_dir = temp.path().join("incoming");
    fs::create_dir(&source_dir).unwrap();
    let first = source_dir.join("a.dcp");
    let copy = source_dir.join("b.dcp");
    let revision = source_dir.join("c.dcp");
    fs::write(&first, dcp("Synthetic Standard")).unwrap();
    fs::write(&copy, dcp("Synthetic Standard")).unwrap();
    let profile_bytes = lx_profiles::write_synthetic_dcp(&lx_profiles::CameraProfile {
        unique_camera_model: "SyntheticCam".into(),
        name: "Synthetic Standard".into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: [1.01, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: None,
        look: None,
        tone_curve: None,
        baseline_exposure_offset: 0.0,
    });
    fs::write(&revision, profile_bytes).unwrap();
    let before = [
        lx_library::hash_file(&first).unwrap(),
        lx_library::hash_file(&copy).unwrap(),
        lx_library::hash_file(&revision).unwrap(),
    ];

    let mut catalogue = Catalogue::open(temp.path().join("library")).unwrap();
    let scan = catalogue.scan_profile_paths(&[source_dir.clone()]);
    assert_eq!(scan.entries.len(), 2);
    let report = catalogue.import_discovered_profiles(&scan).unwrap();
    assert_eq!(report.imported, 2);
    assert_eq!(report.duplicates, 0);
    let again = catalogue.import_discovered_profiles(&scan).unwrap();
    assert_eq!(again.imported, 0);
    assert_eq!(again.duplicates, 2);
    let listed = catalogue.list_imported_profiles().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|p| p.revision == 1));
    assert!(listed.iter().any(|p| p.revision == 2));

    catalogue.backup().unwrap();
    let backups: Vec<_> = fs::read_dir(catalogue.store())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with("-profiles"))
        .collect();
    assert!(!backups.is_empty(), "profile store is included in catalogue backup");

    assert_eq!(lx_library::hash_file(&first).unwrap(), before[0]);
    assert_eq!(lx_library::hash_file(&copy).unwrap(), before[1]);
    assert_eq!(lx_library::hash_file(&revision).unwrap(), before[2]);
}
