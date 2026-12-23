// SPDX-License-Identifier: GPL-3.0-or-later

use lx_camdata::lens::{self, EmbeddedCorrection, ImageMetadata, Method};
use lx_camdata::profiles::{
    Cicp, IccState, ImageProfile, InputProfile, ProfileKind, RasterProfile,
};
use lx_camdata::{CameraData, DngCalibration, DngIlluminant, IdentitySource};

#[test]
fn format_precedence_and_effective_fallback() {
    let camera = CameraData::bundled().identify("Canon", "Canon EOS 5D Mark II");
    let cicp = Some(Cicp {
        primaries: 12,
        transfer: 13,
    });
    let mut image = ImageProfile {
        raster: RasterProfile::Png { icc: true },
        raw: true,
        standard_matrix: Some([0.0; 12]),
        ..ImageProfile::default()
    };
    assert_eq!(image.default_kind(), ProfileKind::EmbeddedIcc);
    image.raster = RasterProfile::AvifHeif { icc: false, cicp };
    assert_eq!(image.default_kind(), ProfileKind::DisplayP3);
    image.raster = RasterProfile::AvifHeif { icc: true, cicp };
    assert_eq!(image.default_kind(), ProfileKind::EmbeddedIcc);
    assert_eq!(
        image.resolve(&camera, image.default_kind(), IccState::Invalid, false),
        InputProfile::Builtin(ProfileKind::LinearRec709)
    );
    image.raster = RasterProfile::None;
    assert_eq!(image.default_kind(), ProfileKind::StandardMatrix);
    assert_eq!(
        image.resolve(&camera, image.default_kind(), IccState::Missing, false),
        InputProfile::Builtin(ProfileKind::LinearRec709)
    );
    assert!(matches!(
        image.resolve(
            &camera,
            ProfileKind::EnhancedMatrix,
            IccState::Missing,
            false
        ),
        InputProfile::Measured(ProfileKind::EnhancedMatrix, _)
    ));
}

#[test]
fn decoded_identity_takes_precedence_over_any_mode_lookup() {
    let data = CameraData::bundled();
    let camera = data
        .rawspeed()
        .cameras()
        .find(|camera| camera.mode.contains("chdk") && !camera.canonical_model.is_empty())
        .expect("the pinned database contains CHDK cameras");
    assert_eq!(data.identify("", "").source, IdentitySource::Exif);
    let decoded = lx_rawspeed::common::ImageMetadata {
        canonical_make: camera.canonical_make.clone(),
        canonical_model: camera.canonical_model.clone(),
        canonical_alias: camera.canonical_alias.clone(),
        ..Default::default()
    };
    let identity = data.identify_rawspeed("", "", &decoded);
    assert_eq!(identity.source, IdentitySource::RawSpeed);
    assert_eq!(identity.alias, decoded.canonical_alias);
}

#[test]
fn unknown_illuminant_prefers_first_matrix_as_d65() {
    let first = [1.0, 0.25, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let calibration = DngCalibration {
        analog_balance: None,
        illuminants: [
            DngIlluminant::default(),
            DngIlluminant {
                color_matrix: Some(first),
                ..Default::default()
            },
            DngIlluminant {
                color_matrix: Some([9.0; 9]),
                ..Default::default()
            },
        ],
    };
    assert_eq!(
        calibration.embedded_matrix().map(|m| m.map(f32::to_bits)),
        Some(first.map(f32::to_bits))
    );
    assert_eq!(DngCalibration::default().embedded_matrix(), None);
}

#[test]
fn lens_uses_native_database_and_prefers_embedded_correction() {
    let mut database = lens::Database::default();
    database.load_data(r#"
        <lensdatabase version="1">
          <mount><name>Test</name></mount>
          <camera><maker>Example</maker><model>Camera 1</model><mount>Test</mount><cropfactor>1.5</cropfactor></camera>
          <lens><maker>Example</maker><model>30mm f/2</model><mount>Test</mount><cropfactor>1.5</cropfactor></lens>
        </lensdatabase>
    "#).unwrap();

    let image = ImageMetadata {
        maker: "Example",
        model: "Camera 1",
        lens: "30mm f/2 or something else",
        crop: 1.0,
        focal: 30.0,
        aperture: 2.0,
        focus_distance: 0.0,
        monochrome: false,
        processed_size: [100, 80],
    };
    let (params, correction) = lens::prepare(&database, image, None, None);
    assert_eq!(correction.method(), Method::Lensfun);
    assert_eq!(params.crop.to_bits(), 1.5f32.to_bits());
    assert_eq!(params.lensfun().lens, "30mm f/2");

    let embedded = EmbeddedCorrection::Dng(Default::default());
    let (params, correction) = lens::prepare(&database, image, None, Some(&embedded));
    assert_eq!(correction.method(), Method::EmbeddedMetadata);
    assert_eq!(params.metadata_version, 1);
}

#[test]
fn fine_tuning_uses_the_first_bracket_without_extrapolating() {
    use lx_camdata::white_balance::{FineTuning, PresetSource, WhiteBalanceDatabase};
    let db = WhiteBalanceDatabase::from_json(
        r#"{
        "version": 1,
        "wb_presets": [{"maker":"Example","models":[{"model":"Camera","presets":[
            {"name":"Daylight","tuning":-2,"channels":[2,1,4,0]},
            {"name":"Daylight","tuning":2,"channels":[4,1,2,0]},
            {"name":"Cloudy","channels":[2,1,2,0]}
        ]}]}]
    }"#,
    )
    .unwrap();
    let camera = CameraData::bundled().identify("Example", "Camera");
    assert_eq!(
        db.fine_tuning(&camera, "daylight"),
        Some(FineTuning {
            min: -2,
            default: -2,
            max: 2
        })
    );
    let matched = db.resolve(&camera, "daylight", 0).unwrap();
    assert_eq!(
        matched.source,
        PresetSource::Interpolated {
            lower: -2,
            upper: 2
        }
    );
    assert_eq!(
        matched.channels.map(f64::to_bits),
        [8.0f64 / 3.0, 1.0, 8.0 / 3.0, 0.0].map(f64::to_bits)
    );
    assert!(db.resolve(&camera, "daylight", 3).is_none());
    assert_eq!(
        db.resolve(&camera, "cloudy", 0).unwrap().source,
        PresetSource::Exact
    );
}

#[test]
fn camera_menu_follows_darktables_combo_builder() {
    use lx_camdata::white_balance::WhiteBalanceDatabase;
    // Nikon D750: twelve tuned groups of 25 steps (-12..12) plus four single-step
    // Kelvin names, in file order. temperature.c:745-810.
    let db = WhiteBalanceDatabase::bundled();
    let d750 = CameraData::bundled().identify("NIKON CORPORATION", "NIKON D750");
    assert_eq!((&*d750.maker, &*d750.model), ("Nikon", "D750"));
    let menu = db.camera_menu(&d750);
    assert_eq!(menu.len(), 16, "{menu:#?}");
    assert_eq!(menu[0].label, "Direct Sunlight");
    assert_eq!(menu[0].name, "direct sunlight");
    assert_eq!((menu[0].min_tuning, menu[0].no_tuning, menu[0].max_tuning), (-12, 0, 12));
    assert!(menu[0].fine_tuning);
    assert_eq!(menu[11].label, "Flash");
    // A single-step Kelvin name has no fine-tuning slider (temperature.c:1898).
    assert_eq!(menu[12].label, "2700K");
    assert_eq!((menu[12].min_tuning, menu[12].no_tuning, menu[12].max_tuning), (0, 0, 0));
    assert!(!menu[12].fine_tuning);

    // Canon EOS R6: six untuned names.
    let r6 = CameraData::bundled().identify("Canon", "Canon EOS R6");
    let menu = db.camera_menu(&r6);
    assert_eq!(
        menu.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
        ["Daylight", "Shade", "Cloudy", "Tungsten", "Cool White Fluorescent", "Flash"]
    );
    assert!(menu.iter().all(|p| !p.fine_tuning));

    // A camera that is not listed has an empty menu, as in darktable.
    let unknown = CameraData::bundled().identify("SONY", "ILCE-7RM5");
    assert_eq!((&*unknown.maker, &*unknown.model), ("Sony", "ILCE-7RM5"));
    assert!(db.camera_menu(&unknown).is_empty());
}

#[test]
fn camera_menu_starts_a_group_at_every_name_change() {
    use lx_camdata::white_balance::{CameraPreset, WhiteBalanceDatabase};
    let db = WhiteBalanceDatabase::from_json(
        r#"{
        "version": 1,
        "wb_presets": [{"maker":"Example","models":[{"model":"Camera","presets":[
            {"name":"Daylight","tuning":-1,"channels":[2,1,4,0]},
            {"name":"Daylight","tuning":1,"channels":[4,1,2,0]},
            {"name":"Cloudy","channels":[2,1,2,0]},
            {"name":"Flash","tuning":0,"channels":[3,1,3,0]},
            {"name":"Flash","tuning":3,"channels":[5,1,5,0]}
        ]}]}]
    }"#,
    )
    .unwrap();
    let camera = CameraData::bundled().identify("Example", "Camera");
    let menu = db.camera_menu(&camera);
    assert_eq!(
        menu,
        vec![
            CameraPreset {
                first: 0,
                name: "daylight".into(),
                label: "Daylight".into(),
                min_tuning: -1,
                // No zero row inside the run: darktable keeps the first row as
                // `no_ft_pos` (temperature.c:775) and shows the default at -1.
                no_tuning: -1,
                max_tuning: 1,
                fine_tuning: true,
            },
            CameraPreset {
                first: 2,
                name: "cloudy".into(),
                label: "Cloudy".into(),
                min_tuning: 0,
                no_tuning: 0,
                max_tuning: 0,
                fine_tuning: false,
            },
            // `temperature.c:779` only looks for further tunings when the first
            // row is non-zero, so this group is not fine-tunable even though a
            // later row carries tuning 3. Real data has the same shape for
            // Minolta DiMAGE A1 "Shade" ([0, 2]).
            CameraPreset {
                first: 3,
                name: "flash".into(),
                label: "Flash".into(),
                min_tuning: 0,
                no_tuning: 0,
                max_tuning: 0,
                fine_tuning: false,
            },
        ]
    );
}
