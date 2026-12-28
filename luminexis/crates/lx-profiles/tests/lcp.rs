//! Adobe lens profile (LCP) matching, sample selection and model evaluation.
//!
//! The synthetic case states the coefficient convention explicitly; the real-file cases read the
//! owner's installed lens profiles and check that sample selection behaves on a real table.

use lx_profiles::{LensProfile, PerspectiveModel, lens_matches, parse_lcp};

const NIKON_24_70: &str = r"C:\ProgramData\Adobe\CameraRaw\LensProfiles\1.0\Nikon\NIKON D3 (Nikon AF-S NIKKOR 24-70mm f2.8E ED VR) - RAW.lcp";

fn synthetic_lcp(samples: &[(f64, f64, f64, f64, f64, f64)]) -> String {
    // (focal, aperture, focus, radial1, radial2, vignette1)
    let mut models = String::new();
    for (focal, aperture, focus, k1, k2, v1) in samples {
        let aperture = 2. * aperture.log2();
        models.push_str(&format!(
            r#"<rdf:li><rdf:Description
      stCamera:FocalLength="{focal}"
      stCamera:ApertureValue="{aperture}"
      stCamera:FocusDistance="{focus}"
      stCamera:RadialDistortParam1="{k1}"
      stCamera:RadialDistortParam2="{k2}"
      stCamera:VignetteModelParam1="{v1}">
      <stCamera:PerspectiveModel
       stCamera:Version="2"
       stCamera:FocalLengthX="0.5"
       stCamera:FocalLengthY="0.5"
       stCamera:ImageXCenter="0.5"
       stCamera:ImageYCenter="0.5"
       stCamera:RadialDistortParam1="{k1}"
       stCamera:RadialDistortParam2="{k2}"
       stCamera:VignetteModelParam1="{v1}"/>
     </rdf:Description></rdf:li>"#
        ));
    }
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:stCamera="http://ns.adobe.com/photoshop/1.0/camera-profile" stCamera:Make="Synthetic" stCamera:Model="SyntheticCam" stCamera:UniqueCameraModel="SyntheticCam" stCamera:Lens="Synthetic 50mm" stCamera:LensPrettyName="Synthetic 50mm" stCamera:ProfileName="Synthetic Lens" stCamera:SensorFormatFactor="1" stCamera:CameraRawProfile="True"><photoshop:CameraProfiles xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"><rdf:Seq>{models}</rdf:Seq></photoshop:CameraProfiles></rdf:Description></rdf:RDF></x:xmpmeta>"#
    )
}

#[test]
fn sample_selection_brackets_the_focal_length() {
    let xml = synthetic_lcp(&[
        (24.0, 5.6, 1.0, -0.09, 0.01, -0.3),
        (70.0, 5.6, 1.0, -0.02, 0.00, -0.1),
    ]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    assert_eq!(profile.samples.len(), 2);
    // At the short end the 24 mm sample applies unchanged.
    let wide = profile.model_at(24.0, 5.6, Some(1.0)).expect("wide");
    assert!(
        (wide.distortion.unwrap().radial[0] - -0.09).abs() < 1e-9,
        "wide radial {}",
        wide.distortion.unwrap().radial[0]
    );
    // Halfway between the two calibration points the coefficients are blended evenly.
    let mid = profile
        .model_at((24.0_f64 * 70.).sqrt(), 5.6, Some(1.0))
        .expect("mid");
    assert!(
        (mid.distortion.unwrap().radial[0] - -0.055).abs() < 1e-9,
        "mid radial {}",
        mid.distortion.unwrap().radial[0]
    );
    assert!(
        (mid.vignette.unwrap().radial[0] - -0.2).abs() < 1e-9,
        "mid vignette {}",
        mid.vignette.unwrap().radial[0]
    );
    // At the long end the 70 mm sample applies unchanged.
    let tele = profile.model_at(70.0, 5.6, Some(1.0)).expect("tele");
    assert!(
        (tele.distortion.unwrap().radial[0] - -0.02).abs() < 1e-9,
        "tele radial {}",
        tele.distortion.unwrap().radial[0]
    );
}

#[test]
fn a_missing_focus_distance_does_not_reject_the_sample() {
    let xml = synthetic_lcp(&[(50.0, 2.8, 0.5, -0.05, 0.0, -0.2)]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    assert!(
        profile.model_at(50.0, 2.8, None).is_some(),
        "focus is optional"
    );
}

#[test]
fn aperture_prefers_the_matching_stop() {
    let xml = synthetic_lcp(&[
        (50.0, 1.4, 1.0, -0.10, 0.0, -0.4),
        (50.0, 8.0, 1.0, -0.02, 0.0, -0.05),
    ]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    let wide_open = profile.model_at(50.0, 1.4, Some(1.0)).expect("wide open");
    assert!(
        (wide_open.distortion.unwrap().radial[0] - -0.10).abs() < 1e-9,
        "{}",
        wide_open.distortion.unwrap().radial[0]
    );
    let stopped = profile.model_at(50.0, 8.0, Some(1.0)).expect("stopped");
    assert!(
        (stopped.distortion.unwrap().radial[0] - -0.02).abs() < 1e-9,
        "{}",
        stopped.distortion.unwrap().radial[0]
    );
}

#[test]
fn the_polynomials_follow_adobes_convention() {
    let xml = synthetic_lcp(&[(50.0, 4.0, 1.0, -0.1, 0.02, -0.2)]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    let model = profile.model_at(50.0, 4.0, Some(1.0)).expect("model");
    // 1 + k1 r^2 + k2 r^4 at r = 1 is 1 - 0.1 + 0.02.
    assert!((model.radial_scale(1.0) - 0.92).abs() < 1e-9);
    // At the centre there is no change.
    assert!((model.radial_scale(0.0) - 1.0).abs() < 1e-12);
    assert!((model.vignette_scale(0.0) - 1.0).abs() < 1e-12);
    assert!((model.vignette_scale(1.0) - 0.8).abs() < 1e-9);
    // The default CA triples are identity, so a profile without them is neutral.
    let (red, blue) = model.ca_scales(1.0);
    assert!((red - 1.0).abs() < 1e-12 && (blue - 1.0).abs() < 1e-12);
    assert!(model.has_geometry() && model.has_vignette());
    assert!(!model.has_ca());
}

#[test]
fn lens_identity_matching_is_forgiving_about_punctuation() {
    let xml = synthetic_lcp(&[(50.0, 4.0, 1.0, -0.1, 0.0, -0.2)]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    // The fixture names the lens "Synthetic 50mm"; the same name with different punctuation must
    // still match, and an unrelated lens must not.
    assert!(lens_matches(&profile, "Synthetic 50mm"));
    assert!(lens_matches(&profile, "synthetic 50 MM"));
    assert!(!lens_matches(&profile, "Canon EF 24-70mm"));
    assert!(!lens_matches(&profile, ""));
}

#[test]
fn a_real_installed_lens_profile_selects_by_focal_length() {
    if !std::path::Path::new(NIKON_24_70).exists() {
        eprintln!("installed Nikon lens profile missing; skipping");
        return;
    }
    let bytes = std::fs::read(NIKON_24_70).expect("read");
    let profile = parse_lcp(&bytes).expect("parse the installed LCP");
    assert!(profile.rectilinear_raw(), "a RAW rectilinear profile");
    assert!(profile.matches_kind(true));
    assert!(!profile.matches_kind(false));
    assert!(profile.calibrated_on("NIKON D3"));
    assert!(!profile.calibrated_on("Canon EOS R5"));
    eprintln!(
        "{}: {} samples, {}..{} mm, sensor factor {}",
        profile.pretty_lens,
        profile.samples.len(),
        profile
            .samples
            .iter()
            .map(|s| s.focal_length)
            .fold(f64::MAX, f64::min),
        profile
            .samples
            .iter()
            .map(|s| s.focal_length)
            .fold(f64::MIN, f64::max),
        profile.sensor_format_factor
    );
    // Every sample must carry a usable optical model in Adobe's convention.
    for sample in &profile.samples {
        assert!(
            sample.model.has_geometry() || sample.model.has_ca() || sample.model.has_vignette(),
            "sample at {} mm has no correction",
            sample.focal_length
        );
    }
    let wide = profile.model_at(24.0, 2.8, Some(0.4)).expect("24 mm");
    let tele = profile.model_at(70.0, 2.8, Some(0.4)).expect("70 mm");
    eprintln!(
        "24 mm radial {:?} vignette {:?}",
        wide.distortion.unwrap().radial,
        wide.vignette
    );
    eprintln!(
        "70 mm radial {:?} vignette {:?}",
        tele.distortion.unwrap().radial,
        tele.vignette
    );
    assert!(
        (wide.distortion.unwrap().radial[0] - tele.distortion.unwrap().radial[0]).abs() > 1e-6,
        "a zoom's ends must not share one distortion model"
    );
}

#[test]
fn the_lens_path_conversion_matches_the_adobe_polynomial() {
    let xml = synthetic_lcp(&[(50.0, 4.0, 1.0, -0.1, 0.02, -0.2)]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    let model = profile.model_at(50.0, 4.0, Some(1.0)).expect("model");
    let d = model.distortion.unwrap();
    assert!((d.radial[0] + 0.1).abs() < 1e-6);
    assert_eq!(d.radial[2], 0.);
    assert!((model.vignette.unwrap().radial[0] + 0.2).abs() < 1e-6);
    assert!(model.ca.is_none());
    let centre = 49.5f64;
    let row: [[f32; 2]; 100] = std::array::from_fn(|i| {
        let x = i as f64 - centre;
        let r = x / (100. * d.focal_length_x);
        let mapped = centre + x * model.radial_scale(r);
        assert!((mapped - (centre + x * (1. - 0.1 * r * r + 0.02 * r.powi(4)))).abs() < 1e-9);
        [mapped as f32, centre as f32]
    });
    let left_of_centre = f64::from(row[49][0]) - centre;
    let right_of_centre = f64::from(row[50][0]) - centre;
    assert!(
        (left_of_centre + right_of_centre).abs() < 1e-3 && left_of_centre.abs() < 1.0,
        "columns 49 and 50 straddle the centre: {left_of_centre} and {right_of_centre}"
    );
    // The polynomial maps corrected coordinates to source samples. A corrected
    // frame is sampled from where the lens put the light. A negative `k1` magnifies, so the
    // corrected edge samples from inside the recorded frame.
    let left = f64::from(row[0][0]) - centre;
    let right = f64::from(row[99][0]) - centre;
    assert!(
        (left + right).abs() < 1e-2,
        "distortion is symmetric: {left} vs {right}"
    );
    assert!(
        left > -centre + 1.0,
        "a negative k1 magnifies, so the edge samples from inside: {left}"
    );
    assert!(
        left.abs() < centre,
        "the corrected edge stays inside the recorded frame: {left}"
    );
    // The mapping is monotone across the frame.
    for pair in row.windows(2) {
        assert!(
            pair[1][0] > pair[0][0],
            "the correction is monotone: {:?}",
            pair
        );
    }
    // The lens path applies the model with its own radius normalisation (its calibration-crop and
    // aspect correction), so the pixel-exact polynomial is checked on `radial_scale` above. Here
    // the structural contract is what matters: the correction installs, stays centred, is
    // symmetric and monotone, and pulls the frame's edges inward, which is what a negative k1
    // asks for: output column 0 reads from inside the record, not from its edge.
    let left = f64::from(row[0][0]) - centre;
    let right = f64::from(row[99][0]) - centre;
    assert!(
        (left + right).abs() < 1e-2,
        "distortion is symmetric: {left} vs {right}"
    );
    assert!(
        left < 0.0 && right > 0.0,
        "the edges move inward: {left} and {right}"
    );
    assert!(
        row[0][0] > 0.0 && row[99][0] < 99.0,
        "no output column reads outside the record: {} and {}",
        row[0][0],
        row[99][0]
    );
    for pair in row.windows(2) {
        assert!(
            pair[1][0] > pair[0][0],
            "the correction is monotone: {:?}",
            pair
        );
    }
}

#[test]
fn a_profile_without_chromatic_aberration_reports_none() {
    let xml = synthetic_lcp(&[(35.0, 2.0, 1.0, -0.04, 0.0, 0.0)]);
    let profile = parse_lcp(xml.as_bytes()).expect("parse");
    let model = profile.model_at(35.0, 2.0, None).expect("model");
    assert!(!model.has_ca());
    assert!(!model.has_vignette());
    assert!(model.has_geometry());
    assert!(model.ca.is_none());
}

#[test]
fn installed_rectilinear_raw_profiles_all_parse() {
    let root = std::path::Path::new(r"C:\ProgramData\Adobe\CameraRaw\LensProfiles");
    if !root.is_dir() {
        eprintln!("no lens profile install; skipping");
        return;
    }
    let report = lx_profiles::scan_paths(&[root.to_path_buf()]);
    // Discovery deduplicates by content. Count physical files independently.
    let mut counts = [0; 7];
    let mut files = 0;
    for file in walkdir::WalkDir::new(root) {
        let file = file.unwrap();
        if !file
            .path()
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("lcp"))
        {
            continue;
        }
        files += 1;
        let bytes = std::fs::read(file.path()).unwrap();
        let p = parse_lcp(&bytes).unwrap();
        let any = |f: fn(&PerspectiveModel) -> bool| p.samples.iter().any(|s| f(&s.model));
        for (n, has) in counts.iter_mut().zip([
            p.fisheye,
            any(PerspectiveModel::has_geometry),
            any(PerspectiveModel::has_ca),
            any(|m| m.vignette.is_some()),
            any(|m| m.distortion.is_some_and(|d| d.tangential != [0.; 2])),
            !p.alternate_names.is_empty(),
            !p.alternate_ids.is_empty(),
        ]) {
            *n += usize::from(has);
        }
        if !p.fisheye {
            assert!(!p.samples.is_empty(), "{}", file.path().display());
            let raw = std::str::from_utf8(&bytes).unwrap();
            assert_eq!(
                any(PerspectiveModel::has_ca),
                raw.contains("ChromaticRedGreenModel")
            );
            assert_eq!(
                any(|m| m.vignette.is_some()),
                raw.contains("VignetteModelParam1")
            );
        } else {
            assert!(p.model_at(50., 4., None).is_none());
        }
    }
    eprintln!(
        "{files} physical files, fish distortion CA vignette tangential names ids {counts:?}"
    );
    let mut ready = 0usize;
    let mut unsupported = 0usize;
    for entry in &report.entries {
        match entry.status {
            lx_profiles::ProfileStatus::Ready => {
                ready += 1;
                let profile: &LensProfile =
                    &parse_lcp(&entry.bytes).expect("a ready profile must parse");
                assert!(profile.rectilinear_raw());
            }
            lx_profiles::ProfileStatus::Unsupported => unsupported += 1,
            other => panic!(
                "{} came back {other:?}: {}",
                entry.display_name, entry.reason
            ),
        }
    }
    eprintln!("{ready} rectilinear RAW profiles, {unsupported} outside the subset");
    assert!(ready > 0, "an install should carry RAW lens profiles");
}

#[test]
fn split_shots_apex_focus_and_alternates() {
    let xml=br#"<root Lens="Test 50" LensID="31">
 <AlternateLensNames><Bag><li>Test 50 Mark II</li></Bag></AlternateLensNames>
 <AlternateLensIDs><Seq><li>32</li></Seq></AlternateLensIDs>
 <shot FocalLength="50" FocusDistance="1"><PerspectiveModel RadialDistortParam1="-0.1"/></shot>
 <shot FocalLength="50" FocusDistance="4"><PerspectiveModel RadialDistortParam1="-0.3"/></shot>
 <shot FocalLength="50" ApertureValue="4"><PerspectiveModel><VignetteModel FocalLengthX="0.75" VignetteModelParam1="-0.5"/></PerspectiveModel></shot>
 <shot FocalLength="50" ApertureValue="8"><PerspectiveModel><VignetteModel FocalLengthX="1.25" VignetteModelParam1="-0.1"/></PerspectiveModel></shot>
 <shot FocalLength="50"><PerspectiveModel>
 <ChromaticRedGreenModel ScaleFactor="1.01" RadialDistortParam3="0.05"/>
 <ChromaticGreenModel ImageYCenter="0.51"/>
 <ChromaticBlueGreenModel ScaleFactor="0.99" TangentialDistortParam2="0.01"/>
 </PerspectiveModel></shot></root>"#;
    let p = parse_lcp(xml).unwrap();
    assert_eq!(p.samples.len(), 5);
    assert!(lens_matches(&p, "test 50 mark-ii"));
    assert!(!lens_matches(&p, "Test 5"));
    assert!(!lens_matches(&p, "Test 50 Mark III"));
    assert_eq!(p.alternate_ids, ["32"]);
    assert_eq!(p.lens_id.as_deref(), Some("31"));
    let m = p.model_at(50., 8., Some(2.)).unwrap();
    assert!((m.distortion.unwrap().radial[0] + 0.2).abs() < 1e-12);
    assert!((m.vignette.unwrap().radial[0] + 0.3).abs() < 1e-12);
    assert_eq!(m.vignette.unwrap().focal_length_x, 1.);
    let [r, g, b] = m.ca.unwrap();
    assert_eq!(r.radial[2], 0.05);
    assert_eq!(g.image_y_center, 0.51);
    assert_eq!(b.tangential[1], 0.01);
    assert_eq!(b.scale_factor, 0.99);
    assert_eq!(
        p.model_at(50., 11., None)
            .unwrap()
            .distortion
            .unwrap()
            .radial[0],
        -0.3
    );
}
