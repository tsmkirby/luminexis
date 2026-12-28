use lx_profiles::{
    CameraProfile, ProfileKind, ProfileStatus, ProfileStore, classify_bytes, identity_matrix,
    parse_cube, parse_dcp, parse_lcp, parse_look, parse_xml, scan_paths, write_synthetic_dcp,
};
use std::{fs, path::Path};

fn camera() -> CameraProfile {
    CameraProfile {
        unique_camera_model: "SyntheticCam".into(),
        name: "Synthetic Standard".into(),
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
    }
}

fn lcp_xml() -> &'static str {
    r#"<?xml version="1.0"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:stCamera="http://ns.adobe.com/photoshop/1.0/camera-profile"
    stCamera:Make="Synthetic"
    stCamera:Model="SyntheticCam"
    stCamera:UniqueCameraModel="SyntheticCam"
    stCamera:Lens="Synthetic 50mm"
    stCamera:LensPrettyName="Synthetic 50mm"
    stCamera:ProfileName="Synthetic Lens"
    stCamera:SensorFormatFactor="1"
    stCamera:CameraRawProfile="True">
   <stCamera:PerspectiveModel>
    <rdf:Description
      stCamera:FocalLength="50"
      stCamera:ApertureValue="2.8"
      stCamera:RadialDistortParam1="-0.01"
      stCamera:RadialDistortParam2="0.001"
      stCamera:RadialDistortParam3="0"
      stCamera:VignetteModelParam1="-0.2"
      stCamera:ChromaticRedGreenParam1="0.0001"
      stCamera:ChromaticBlueGreenParam1="-0.0001"/>
   </stCamera:PerspectiveModel>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
}

fn look_xml() -> &'static str {
    r#"<?xml version="1.0"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    crs:PresetType="Look"
    crs:UUID="11111111-2222-3333-4444-555555555555"
    crs:Name="Synthetic Look"
    crs:Group="Vintage"
    crs:Amount="1"
    crs:CameraProfile="Synthetic Standard"/>
 </rdf:RDF>
</x:xmpmeta>"#
}

#[test]
fn synthetic_dcp_round_trip_reads_identity_matrix() {
    let bytes = write_synthetic_dcp(&camera());
    let parsed = parse_dcp(&bytes).expect("parse synthetic dcp");
    assert_eq!(parsed.unique_camera_model, "SyntheticCam");
    assert_eq!(parsed.name, "Synthetic Standard");
    assert!((parsed.color_matrix1[0] - 1.0).abs() < 1e-6);
}

#[test]
fn invalid_table_dimensions_are_rejected() {
    let mut profile = camera();
    profile.huesat = Some(lx_profiles::HueSatMap {
        hue_divs: 2,
        sat_divs: 2,
        val_divs: 1,
        encoding: 0,
        data1: vec![0.0; 3],
        data2: None,
    });
    let bytes = write_synthetic_dcp(&profile);
    assert!(parse_dcp(&bytes).is_err());
}

#[test]
fn xml_rejects_external_entities() {
    let xml = br#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><x>&xxe;</x>"#;
    assert!(parse_xml(xml).is_err());
}

#[test]
fn look_and_lcp_and_cube_parse() {
    let lcp = parse_lcp(lcp_xml().as_bytes()).unwrap();
    assert_eq!(lcp.pretty_lens, "Synthetic 50mm");
    assert!(lcp.rectilinear_raw());
    let look = parse_look(look_xml().as_bytes()).unwrap();
    assert_eq!(look.name, "Synthetic Look");
    let cube = parse_cube(
        b"TITLE \"id\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
    )
    .unwrap();
    assert_eq!(cube.size, 2);
    let mid = cube.sample([0.5, 0.5, 0.5]);
    assert!((mid[0] - 0.5).abs() < 1e-5);
}

#[test]
fn scan_dedupes_identical_files_and_keeps_revisions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("CameraProfiles")).unwrap();
    let dcp = write_synthetic_dcp(&camera());
    fs::write(root.join("CameraProfiles/a.dcp"), &dcp).unwrap();
    fs::write(root.join("CameraProfiles/b.dcp"), &dcp).unwrap();
    let mut revision = camera();
    revision.name = "Synthetic Standard v2".into();
    fs::write(
        root.join("CameraProfiles/c.dcp"),
        write_synthetic_dcp(&revision),
    )
    .unwrap();
    fs::write(root.join("look.xmp"), look_xml()).unwrap();
    fs::write(root.join("lens.lcp"), lcp_xml()).unwrap();
    let report = scan_paths(&[root.to_path_buf()]);
    let dcps: Vec<_> = report
        .entries
        .iter()
        .filter(|e| e.kind == Some(ProfileKind::CameraDcp))
        .collect();
    assert_eq!(dcps.len(), 2, "byte-identical DCPs collapse; revisions stay");
    assert!(report.entries.iter().any(|e| e.kind == Some(ProfileKind::LookXmp)
        && e.status == ProfileStatus::Ready));
    assert!(report.entries.iter().any(|e| e.kind == Some(ProfileKind::LensLcp)));
}

#[test]
fn store_copies_without_touching_originals() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("src.dcp");
    let bytes = write_synthetic_dcp(&camera());
    fs::write(&source, &bytes).unwrap();
    let before = fs::read(&source).unwrap();
    let store = ProfileStore::open(temp.path().join("store")).unwrap();
    let stored = store.put(ProfileKind::CameraDcp, &bytes).unwrap();
    assert!(stored.path.is_file());
    assert_eq!(fs::read(&source).unwrap(), before);
    let again = store.put(ProfileKind::CameraDcp, &bytes).unwrap();
    assert_eq!(stored.hash, again.hash);
}

#[test]
fn classify_marks_develop_presets_unsupported() {
    let xml = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Normal" crs:Exposure2012="0.5"/></rdf:RDF></x:xmpmeta>"#;
    let item = classify_bytes(Path::new("preset.xmp"), xml.to_vec());
    assert_eq!(item.status, ProfileStatus::Unsupported);
}

#[test]
fn profile_curve_missing_explicit_none_and_linear() {
    for curve in [None, Some(vec![]), Some(vec![(0.,0.), (1.,1.)])] {
        let mut p = camera();
        p.tone_curve = curve.clone();
        assert_eq!(parse_dcp(&write_synthetic_dcp(&p)).unwrap().tone_curve, curve);
    }
}
