use lx_jpeg::{
    decode, encode_lossless, encode_rgb, ColorSpace, DecodeOptions, EncodeOptions, ErrorKind,
    LosslessSettings, Marker, Progression, RestartInterval, Scan,
};

#[test]
fn export_rejects_invalid_input_instead_of_emitting_a_partial_file() {
    let options = EncodeOptions::default();
    assert_eq!(
        encode_rgb(&[0, 1], 1, 1, &options).unwrap_err().kind,
        ErrorKind::InvalidFrame,
    );
    let options = EncodeOptions {
        markers: &[Marker {
            code: 0xd9,
            payload: &[],
        }],
        ..options
    };
    assert_eq!(
        encode_rgb(&[0, 1, 2], 1, 1, &options).unwrap_err().kind,
        ErrorKind::InvalidMarker,
    );
}

#[test]
fn progressive_rejects_ac_before_dc() {
    let options = EncodeOptions {
        progression: Progression::Custom(&[Scan {
            components: &[0],
            start: 1,
            end: 63,
            high: 0,
            low: 0,
        }]),
        ..EncodeOptions::default()
    };
    assert!(matches!(
        encode_rgb(&[0, 1, 2], 1, 1, &options).unwrap_err().kind,
        ErrorKind::InvalidScanProgression { start: 1, .. },
    ));
}

#[test]
fn predictive_roundtrip_handles_category_16_and_restart_rows() {
    let samples = [0u16, 32768, 65535, 12345, 22222, 0];
    let options = EncodeOptions {
        restart: RestartInterval::Rows(1),
        ..EncodeOptions::default()
    };
    let settings = LosslessSettings {
        precision: 16,
        predictor: 7,
        point_transform: 0,
    };
    let jpeg = encode_lossless(&samples, 3, 2, ColorSpace::Gray, settings, &options).unwrap();
    let image = decode(&jpeg, DecodeOptions::default()).unwrap();
    assert_eq!(image.precision, 16);
    assert_eq!(image.samples, samples);
}
