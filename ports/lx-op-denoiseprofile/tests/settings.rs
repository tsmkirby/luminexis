// SPDX-License-Identifier: GPL-3.0-or-later
use lx_op_denoiseprofile::{
    Camera, Coefficients, Params, ProfileDatabase, ProfileSource, RGB, WAVELETS_AUTO, commit,
};

#[test]
fn shipped_profiles_resolve_exact_bracket_and_generic() {
    let db = ProfileDatabase::shipped();
    let camera = Camera {
        maker: "Nikon Corporation",
        model: "Z 50",
        iso: 100.0,
        ..Camera::default()
    };
    let exact = db.resolve(camera, false);
    assert!(matches!(exact.source, ProfileSource::Exact(_)));
    let middle = db.resolve(
        Camera {
            iso: 150.75,
            ..camera
        },
        false,
    );
    let upper = db.resolve(
        Camera {
            iso: 200.0,
            ..camera
        },
        false,
    );
    assert_eq!(
        middle.source,
        ProfileSource::Interpolated {
            lower: 100,
            upper: 200
        }
    );
    assert_eq!(middle.effective_iso, 150);
    for c in 0..3 {
        assert_eq!(
            middle.coefficients.a[c].to_bits(),
            (0.5 * exact.coefficients.a[c] + 0.5 * upper.coefficients.a[c]).to_bits()
        );
    }
    for other in [
        Camera {
            iso: 50.0,
            ..camera
        },
        Camera {
            iso: 1_000_000.0,
            ..camera
        },
        Camera {
            model: "Z50",
            ..camera
        },
        Camera {
            maker: "Unknown",
            ..camera
        },
    ] {
        assert_eq!(db.resolve(other, false).coefficients, Coefficients::GENERIC);
    }
    let shifted = Camera {
        iso: 400.0,
        highlight_preservation_ev: 2.99,
        ..camera
    };
    let defaults = Params::for_image(Some(&db), shifted);
    assert_eq!(defaults.coefficients.a[0], -1.0);
    assert_eq!(defaults.compensate_hilite_pres, 1);
    assert_eq!(
        commit(&defaults, Some(&db), shifted).coefficients,
        exact.coefficients
    );
}

#[test]
fn override_skip_and_first_model_are_respected() {
    let db = ProfileDatabase::from_json(
        r#"{"version":0,"noiseprofiles":[{"maker":"Nikon","models":[
        {"model":"Z 50","profiles":[
            {"name":"high","iso":300,"a":[3,6,9],"b":[0,0,0]},
            {"name":"skip","iso":200,"a":[8,8,8],"b":[0,0,0],"skip":true},
            {"name":"low","iso":100,"a":[1,2,3],"b":[0,0,0]}]},
        {"model":"Z 50","profiles":[{"name":"duplicate","iso":200,"a":[9,9,9],"b":[0,0,0]}]}
    ]}]}"#,
    )
    .unwrap();
    let camera = Camera {
        maker: "Nikon",
        model: "Z 50",
        iso: 200.0,
        ..Camera::default()
    };
    assert_eq!(db.resolve(camera, false).coefficients.a, [2.0, 4.0, 6.0]);
    assert!(ProfileDatabase::from_json(r#"{"version":1,"noiseprofiles":[]}"#).is_none());
}

#[test]
fn history_decodes_v9_logical_extent_and_c_intermediate() {
    let mut params = Params {
        mode: WAVELETS_AUTO,
        ..Params::default()
    };
    for c in 0..4 {
        params.y[c] = std::array::from_fn(|k| (7 * c + k) as f32 / 32.0);
    }
    let encoded = params.to_history();
    let logical: Vec<_> = [&encoded[..172], &encoded[228..340], &encoded[396..408]].concat();
    let narrow = Params::from_history(9, &logical, None).unwrap();
    let padded = Params::from_history(9, &encoded, None).unwrap();
    assert_eq!(narrow.to_history(), padded.to_history());
    assert_eq!(narrow.y[..4], params.y[..4]);
    assert_eq!(narrow.y[4..], [[0.5; 7]; 2]);
    assert_eq!(narrow.wavelet_color_mode, RGB);
    assert_eq!(narrow.compensate_hilite_pres, 0);
    assert!(Params::from_history(9, &logical[..295], None).is_err());
}

#[test]
fn current_history_preserves_words_and_v11_appends_false() {
    let params = Params {
        wb_adaptive_anscombe: -5,
        coefficients: Coefficients {
            a: [-0.0, 1.0, f32::from_bits(0x7fc00042)],
            b: [0.0; 3],
        },
        ..Params::default()
    };
    let blob = params.to_history();
    assert_eq!(
        Params::from_history(12, &blob, None).unwrap().to_history(),
        blob
    );
    let upgraded = Params::from_history(11, &blob[..412], None)
        .unwrap()
        .to_history();
    assert_eq!(upgraded[..412], blob[..412]);
    assert_eq!(upgraded[412..], [0; 4]);
    assert!(Params::from_history(13, &blob, None).is_err());
}

#[test]
fn stock_chroma_preset_only_zeroes_luma_force() {
    let p = Params::chroma_only();
    let committed = commit(&p, None, Camera::default());
    assert_eq!(committed.force[4], [0.0; 7]);
    assert_eq!(committed.force[5], [0.5; 7]);
    assert_eq!(committed.coefficients, Coefficients::GENERIC);
}
