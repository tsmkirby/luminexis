//! Gate 1: the committed data, byte for byte (tolerance 0).
//!
//! `commit_params` is a pure function of the params blob and the pipeline state, so the
//! capture's 192-byte piece is a complete oracle for it: every field — the normalized MIX,
//! the saturation/lightness/grey vectors, the illuminant in its LMS/XYZ basis, the Bradford
//! exponent, the inverted gamut, and the three enums — has to match exactly.
//!
//! The `legacy-*` captures exercise `legacy_params` the same way: the module's own migration
//! was run on the stored v1/v2 bytes and its return value, size, version and output bytes were
//! recorded, so the port's migration must reproduce all four.

mod common;

use common::{cases, hex, ulp_delta};
use lx_op_channelmixerrgb::{
    commit_params, legacy_params, Adaptation, CommitContext, Params, Piece, HISTORY_VERSION,
    PIECE_BYTES,
};

/// Every field of the captured piece, as the module itself lays it out.
fn diffs(got: &Piece, want: &[u8]) -> Vec<String> {
    let got = got.to_bytes();
    let mut out = Vec::new();
    let names: [(usize, &str); 47] = [
        (0, "MIX[0][0]"), (4, "MIX[0][1]"), (8, "MIX[0][2]"), (12, "MIX[0][3]"),
        (16, "MIX[1][0]"), (20, "MIX[1][1]"), (24, "MIX[1][2]"), (28, "MIX[1][3]"),
        (32, "MIX[2][0]"), (36, "MIX[2][1]"), (40, "MIX[2][2]"), (44, "MIX[2][3]"),
        (48, "MIX[3][0]"), (52, "MIX[3][1]"), (56, "MIX[3][2]"), (60, "MIX[3][3]"),
        (64, "saturation[0]"), (68, "saturation[1]"), (72, "saturation[2]"), (76, "saturation[3]"),
        (80, "lightness[0]"), (84, "lightness[1]"), (88, "lightness[2]"), (92, "lightness[3]"),
        (96, "grey[0]"), (100, "grey[1]"), (104, "grey[2]"), (108, "grey[3]"),
        (112, "illuminant[0]"), (116, "illuminant[1]"), (120, "illuminant[2]"), (124, "illuminant[3]"),
        (128, "p"), (132, "gamut"), (136, "apply_grey"), (140, "clip"),
        (144, "adaptation"), (148, "illuminant_type"), (152, "version"),
        (156, "padding 156"), (160, "padding 160"), (164, "padding 164"), (168, "padding 168"),
        (172, "padding 172"), (176, "padding 176"), (180, "padding 180"), (184, "padding 184"),
    ];
    for (off, name) in names {
        let g = u32::from_le_bytes(got[off..off + 4].try_into().unwrap());
        let w = u32::from_le_bytes(want[off..off + 4].try_into().unwrap());
        if g != w {
            let gf = f32::from_bits(g);
            let wf = f32::from_bits(w);
            out.push(format!(
                "{name} +{off}: got {g:#010x} ({gf:?}) want {w:#010x} ({wf:?}), {} ulp",
                ulp_delta(gf, wf)
            ));
        }
    }
    let tail = u32::from_le_bytes(got[188..192].try_into().unwrap());
    let want_tail = u32::from_le_bytes(want[188..192].try_into().unwrap());
    if tail != want_tail {
        out.push(format!("padding 188: got {tail:#010x} want {want_tail:#010x}"));
    }
    out
}

#[test]
fn every_captured_piece_commits_bit_exactly() {
    let mut checked = 0;
    let mut failures = Vec::new();
    for case in cases() {
        if !case.is_pixel_case() {
            continue;
        }
        let want = case.commit_bytes();
        if want.len() != PIECE_BYTES {
            failures.push(format!("{}: piece is {} bytes, not {PIECE_BYTES}", case.name, want.len()));
            continue;
        }
        let params = case.params();
        let piece = commit_params(&params, &case.commit_context());
        let d = diffs(&piece, &want);
        if !d.is_empty() {
            failures.push(format!("{}:\n  {}", case.name, d.join("\n  ")));
        }
        checked += 1;
    }
    assert!(checked >= 40, "only {checked} pixel cases were checked");
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
}

/// The committed adapters have to be the ones the capture recorded: the `CAMERA` selector
/// upgrades to CAT16 at commit time (channelmixerrgb.c:3120-3121).
#[test]
fn the_committed_enums_are_the_captured_ones() {
    for case in cases() {
        if !case.is_pixel_case() {
            continue;
        }
        let want = Piece::from_bytes(&case.commit_bytes()).unwrap();
        let got = commit_params(&case.params(), &case.commit_context());
        assert_eq!(got.adaptation, want.adaptation, "{} adaptation", case.name);
        assert_eq!(got.illuminant_type, want.illuminant_type, "{} illuminant type", case.name);
        assert_eq!(got.version, want.version, "{} saturation version", case.name);
        assert_eq!(got.apply_grey, want.apply_grey, "{} apply_grey", case.name);
        assert_eq!(got.clip, want.clip, "{} clip", case.name);
        // The CAMERA selector resolves to a white the locus classifier accepts.
        if case.params().illuminant == lx_op_channelmixerrgb::Illuminant::Camera {
            assert_eq!(got.adaptation, Adaptation::Cat16, "{} camera upgrade", case.name);
        }
    }
}

/// `legacy_params` returns `(0, 160, 3)` and the exact migrated bytes for v1 and v2.
#[test]
fn history_migration_reproduces_the_module_byte_for_byte() {
    let mut checked = 0;
    for case in cases() {
        if case.v.get("probe").and_then(|p| p.as_str()) != Some("legacy_params") {
            continue;
        }
        let old_version = case.v["legacy_version"].as_i64().unwrap() as i32;
        let old = hex(case.v["legacy_params_hex"].as_str().unwrap());
        let want_bytes = hex(case.v["migrated_params_hex"].as_str().unwrap());
        let (params, migration) = legacy_params(&old, old_version).unwrap();
        assert_eq!(case.v["return"].as_i64().unwrap(), 0, "{} capture return", case.name);
        assert_eq!(migration.new_version, case.v["new_version"].as_i64().unwrap() as i32, "{} version", case.name);
        assert_eq!(migration.new_size, case.v["new_size"].as_u64().unwrap() as usize, "{} size", case.name);
        assert_eq!(case.v["current_version"].as_i64().unwrap(), HISTORY_VERSION as i64);
        assert_eq!(params.to_bytes().as_slice(), want_bytes.as_slice(), "{} migrated bytes", case.name);
        // And the migrated params commit to the piece the capture recorded.
        let piece = commit_params(&params, &case.commit_context());
        let d = diffs(&piece, &case.commit_bytes());
        assert!(d.is_empty(), "{}: piece after migration differs:\n  {}", case.name, d.join("\n  "));
        checked += 1;
    }
    assert_eq!(checked, 2, "expected the v1 and v2 history captures");
}

/// A version the source refuses (`legacy_params` returns 1) is refused here too.
#[test]
fn unsupported_history_versions_are_refused() {
    for v in [0, 3, 4, 99] {
        assert!(legacy_params(&[0u8; 160], v).is_err(), "version {v} should be refused");
    }
    for v in [1, 2] {
        assert!(legacy_params(&[0u8; 155], v).is_err(), "a short v{v} blob should be refused");
    }
}

/// The defaults in the source's introspection table, and `init`'s identity mixer.
#[test]
fn defaults_are_the_introspection_table() {
    let d = Params::default();
    assert_eq!(d.red, [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(d.green, [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(d.blue, [0.0, 0.0, 1.0, 0.0]);
    assert_eq!(d.saturation, [0.0; 4]);
    assert_eq!(d.grey, [0.0; 4]);
    assert_eq!(d.illuminant, lx_op_channelmixerrgb::Illuminant::D);
    assert_eq!(d.illum_fluo, 2);
    assert_eq!(d.illum_led, 4);
    assert_eq!(d.adaptation, Adaptation::Cat16);
    assert_eq!((d.x, d.y), (0.333, 0.333));
    assert_eq!(d.temperature, 5003.0);
    assert_eq!(d.gamut, 1.0);
    assert!(d.clip);
    assert_eq!(d.version, lx_op_channelmixerrgb::Version::V3);

    // The captured `defaults` case is exactly this table.
    let case = cases().into_iter().find(|c| c.name == "defaults").expect("defaults fixture");
    assert_eq!(case.params(), d);
    // And it commits to the identity MIX with the D50 white: a no-op adaptation.
    let piece = commit_params(&d, &CommitContext::synthetic());
    assert_eq!(piece.mix[0][..3], [1.0, 0.0, 0.0]);
    assert_eq!(piece.mix[1][..3], [0.0, 1.0, 0.0]);
    assert_eq!(piece.mix[2][..3], [0.0, 0.0, 1.0]);
    assert_eq!(piece.gamut, 1.0);
    assert!(!piece.apply_grey);
}

/// The white-balance resolve is what the RAW captures recorded: for a `CAMERA` selector the
/// classifier picks CAT16 and the as-shot chromaticity comes from the camera matrix.
#[test]
fn camera_white_and_locus_classifier_match_the_capture() {
    let case = cases().into_iter().find(|c| c.name == "basic-wb-as-shot-camera").expect("camera fixture");
    let params = case.params();

    // `_check_if_close_to_daylight` on the as-shot chromaticity: BB or D within 0.005 in
    // CIE 1960 uv, CUSTOM beyond it, and CAT16 either way. The Z 6 II's as-shot white is a
    // black body here (the dossier's P4-22 note records BB at 4075.5 K).
    let (t, illuminant, adaptation) = lx_op_channelmixerrgb::check_if_close_to_daylight(params.x, params.y);
    assert_eq!(adaptation, Adaptation::Cat16);
    assert!(matches!(
        illuminant,
        lx_op_channelmixerrgb::Illuminant::Bb | lx_op_channelmixerrgb::Illuminant::Custom
    ), "as-shot white classified as {illuminant:?}");
    assert!((t - 4075.5).abs() < 5.0, "as-shot CCT {t} is not the recorded 4075.5 K");

    // The camera matrix's D65 white, which is the process-time refresh target.
    let image = lx_op_channelmixerrgb::CameraImage::nikon_z6_2([1.7265625, 1.0, 1.3359375, 0.0]);
    let d65 = lx_op_channelmixerrgb::Chroma {
        wb_coeffs: [1.7265625, 1.0, 1.3359375, 0.0],
        d65_coeffs: [2.025319, 1.0, 1.1632293, f64::INFINITY],
        as_shot: [1.7265625, 1.0, 1.3359375, 0.0],
        late_correction: false,
    };
    let custom = lx_op_channelmixerrgb::white_balance_coeff(&d65, true);
    let (x, y) = lx_op_channelmixerrgb::find_temperature_from_raw_coeffs(&image, Some(custom))
        .expect("camera white");
    // The recorded chromaticity of that white (see the fixture's own `params` and the
    // process-time LMS in `basic-wb-as-shot-camera.json`).
    assert!((x - 0.3456685).abs() < 1e-6, "camera D65 x {x}");
    assert!((y - 0.3585228).abs() < 1e-6, "camera D65 y {y}");
}
