use lx_jpeg::{
    decode, decode_coefficients, decode_coefficients_with_limit, decode_with_diagnostics,
};
use lx_jpeg::{DecodeOptions, ErrorKind, WarningKind};

fn segment(data: &mut Vec<u8>, marker: u8, payload: &[u8]) {
    data.extend([0xff, marker]);
    data.extend(u16::try_from(payload.len() + 2).unwrap().to_be_bytes());
    data.extend(payload);
}

fn gray_jpeg() -> Vec<u8> {
    let mut data = vec![0xff, 0xd8];
    let mut quantization = [1; 65];
    quantization[0] = 0;
    segment(&mut data, 0xdb, &quantization);
    segment(&mut data, 0xc0, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
    let mut table = [0; 18];
    table[1] = 1;
    segment(&mut data, 0xc4, &table);
    table[0] = 0x10;
    segment(&mut data, 0xc4, &table);
    segment(&mut data, 0xda, &[1, 1, 0, 0, 63, 0]);
    data.extend([0x3f, 0xff, 0xd9]);
    data
}

#[test]
fn decodes_a_single_dc_and_eob_at_the_marker_boundary() {
    let jpeg = gray_jpeg();
    let coefficients = decode_coefficients(&jpeg).unwrap();
    assert_eq!(coefficients.components[0].blocks, [[0; 64]]);
    let image = decode(&jpeg, DecodeOptions::default()).unwrap();
    assert_eq!((image.width, image.height, image.components), (1, 1, 1));
    assert_eq!(image.samples, [128]);
    assert_eq!(
        decode_coefficients_with_limit(&jpeg, 0).unwrap_err().kind,
        ErrorKind::ResourceLimit,
    );
}

#[test]
fn reports_marker_warnings_and_returns_pixels() {
    let mut jpeg = gray_jpeg();
    jpeg.truncate(jpeg.len() - 2);
    jpeg.splice(2..2, b"junk".iter().copied());
    let (image, warnings) = decode_with_diagnostics(&jpeg, DecodeOptions::default());
    assert_eq!(image.unwrap().samples, [128]);
    assert_eq!(warnings.len(), 2);
    assert_eq!(
        warnings[0].kind,
        WarningKind::ExtraneousBytes {
            count: 4,
            next_marker: 0xdb
        }
    );
    assert_eq!(warnings[1].kind, WarningKind::PrematureEndOfFile);
}

#[test]
fn conceals_a_truncated_scan_and_reports_the_input_and_entropy_warnings() {
    let mut jpeg = gray_jpeg();
    jpeg.truncate(jpeg.len() - 3);
    let (image, warnings) = decode_with_diagnostics(&jpeg, DecodeOptions::default());
    assert_eq!(image.unwrap().samples, [128]);
    assert_eq!(
        warnings
            .iter()
            .map(|warning| warning.kind)
            .collect::<Vec<_>>(),
        [
            WarningKind::PrematureEndOfFile,
            WarningKind::PrematureEntropyMarker
        ]
    );
}
