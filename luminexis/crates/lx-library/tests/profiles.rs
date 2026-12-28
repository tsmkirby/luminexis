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

#[test]
fn look_revisions_use_sha256() {
    let temp=test_support::scratch("look-import-");
    let bytes=b"LUT_1D_SIZE 2\n0 0 0\n1 1 1";
    let path=temp.path().join("neutral.cube");
    fs::write(&path,bytes).unwrap();
    let mut cat=Catalogue::open(temp.path().join("catalogue")).unwrap();
    let scan=cat.scan_profile_paths(&[path]);
    assert_eq!(cat.import_discovered_profiles(&scan).unwrap().imported,1);
    let hash=lx_profiles::look_hash(bytes);
    assert_eq!(cat.list_imported_profiles().unwrap()[0].hash,hash);
    let store=lx_profiles::ProfileStore::open(cat.store().join("profiles")).unwrap();
    assert_eq!(store.read(&hash,lx_profiles::ProfileKind::Cube).unwrap(),bytes);
}

#[test]
fn profiles_follow_their_name_to_another_body() {
    let temp = test_support::scratch("profile-body-");
    let make = |camera: &str, name: &str, gain: f64| {
        let mut p = lx_profiles::parse_dcp(&dcp(name)).unwrap();
        p.unique_camera_model = camera.into();
        p.color_matrix1[0] = gain;
        write_synthetic_dcp(&p)
    };
    let files = [
        make("Nikon D750", "Standard", 1.), make("Nikon D850", "Standard", 1.1),
        make("Nikon D750", "Vivid", 1.2),
    ];
    let paths: Vec<_> = files.iter().enumerate().map(|(i, bytes)| {
        let path = temp.path().join(format!("{i}.dcp"));
        fs::write(&path, bytes).unwrap();
        path
    }).collect();
    let mut cat = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let scan = cat.scan_profile_paths(&paths);
    assert_eq!(cat.import_discovered_profiles(&scan).unwrap().imported, 3);
    let hash = files.each_ref().map(|bytes| lx_profiles::hash_bytes(bytes));
    let body = |model: &str| ("NIKON CORPORATION".to_string(), model.to_string());
    assert_eq!(cat.camera_profile_named(body("NIKON D850"), "standard"), Some(hash[1]));
    assert_eq!(cat.camera_profile_named(body("NIKON D850"), "Vivid"), None);
    assert_eq!(cat.camera_profiles_for_body(body("NIKON D850"), &[hash[0], hash[2], [9; 32]]), [Some(hash[1]), None, None]);
    assert_eq!(cat.camera_profiles_for_body(body("NIKON D750"), &[hash[0], hash[2]]), [Some(hash[0]), Some(hash[2])]);
}

#[test]
fn cancelled_profile_import_keeps_completed_files_and_can_resume() {
    let temp = test_support::scratch("cancel-profiles-");
    let paths: Vec<_> = (0..3).map(|i| {
        let path = temp.path().join(format!("{i}.dcp"));
        fs::write(&path, dcp(&format!("Synthetic {i}"))).unwrap();
        path
    }).collect();
    let before: Vec<_> = paths.iter().map(|path| lx_library::hash_file(path).unwrap()).collect();
    let mut cat = Catalogue::open(temp.path().join("library")).unwrap();
    let calls = std::cell::Cell::new(0);
    let scan = lx_profiles::scan_paths_until(&paths, || {
        calls.set(calls.get() + 1);
        calls.get() > 4
    });
    assert_eq!(scan.entries.len(), 1);
    let scan = cat.scan_profile_paths(&paths);
    calls.set(0);
    let report = cat.import_discovered_profiles_until(&scan, || {
        calls.set(calls.get() + 1);
        calls.get() > 1
    }).unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(cat.list_imported_profiles().unwrap().len(), 1);
    let remaining = cat.import_discovered_profiles(&scan).unwrap();
    assert_eq!((remaining.imported, remaining.duplicates), (2, 1));
    assert_eq!(paths.iter().map(|path| lx_library::hash_file(path).unwrap()).collect::<Vec<_>>(), before);
}
