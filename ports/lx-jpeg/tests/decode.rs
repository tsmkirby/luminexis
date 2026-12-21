use lx_jpeg::{
    decode, decode_coefficients, decode_coefficients_with_limit, decode_with_diagnostics,
};
use lx_jpeg::{
    DecodeOptions, ErrorKind, ScanStatus, ScanlineDecoder, StreamingDecoder, WarningKind,
};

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

#[test]
fn marker_inside_fast_mcu_retries_with_the_original_state() {
    let pixels = (0..16 * 16 * 3)
        .map(|i| ((i * 71 + i / 7 * 19) & 255) as u8)
        .collect::<Vec<_>>();
    let jpeg = lx_jpeg::encode_rgb(&pixels, 16, 16, &lx_jpeg::EncodeOptions::default()).unwrap();
    let sos = jpeg
        .windows(2)
        .position(|bytes| bytes == [0xff, 0xda])
        .unwrap();
    let header = u16::from_be_bytes([jpeg[sos + 2], jpeg[sos + 3]]) as usize;
    for prefix in [9, 17, 37] {
        let mut short = jpeg[..sos + 2 + header + prefix].to_vec();
        short.extend([0xff, 0xd9]);
        let (expected, warnings) = decode_with_diagnostics(&short, DecodeOptions::default());
        assert!(warnings
            .iter()
            .any(|warning| warning.kind == WarningKind::PrematureEntropyMarker));

        // Bytes after EOI count toward the fast-path window but are never image data.
        let mut long = short;
        long.resize(long.len() + 6 * 512, 0);
        let (actual, actual_warnings) = decode_with_diagnostics(&long, DecodeOptions::default());
        assert_eq!(actual.unwrap().samples, expected.unwrap().samples);
        assert_eq!(actual_warnings, warnings);
    }
}
#[test]
fn streaming_resumes_across_split_lengths_and_marker_prefixes() {
    let mut data = gray_jpeg();
    data.splice(2..2, [1, 2, 0xff, 0, 3, 0xff]);
    let options = DecodeOptions::default();
    let (expected, expected_warnings) = decode_with_diagnostics(&data, options);
    let mut decoder = StreamingDecoder::new(options, data.len());
    assert_eq!(decoder.render().unwrap_err().kind, ErrorKind::NoOutputScan);
    for byte in &data[..data.len() - 1] {
        decoder.push(&[*byte]).unwrap();
        assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Suspended);
        assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Suspended);
    }
    decoder.push(&data[data.len() - 1..]).unwrap();
    assert_eq!(
        decoder.advance_scan().unwrap(),
        ScanStatus::ScanCompleted(1)
    );
    assert_eq!(decoder.render().unwrap().samples, expected.unwrap().samples);
    assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Complete);
    assert_eq!(decoder.warnings(), expected_warnings);
}

#[test]
fn streaming_conceals_truncation_only_after_actual_eof() {
    let mut data = gray_jpeg();
    data.truncate(data.len() - 3);
    let options = DecodeOptions::default();
    let (expected, expected_warnings) = decode_with_diagnostics(&data, options);
    let mut decoder = StreamingDecoder::new(options, data.len());
    decoder.push(&data).unwrap();
    assert_eq!(
        decoder.push(&[0]).unwrap_err().kind,
        ErrorKind::ResourceLimit
    );
    assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Suspended);
    assert!(decoder.warnings().is_empty());
    decoder.finish_input();
    assert_eq!(decoder.push(&[0]).unwrap_err().kind, ErrorKind::InputClosed);
    assert_eq!(
        decoder.advance_scan().unwrap(),
        ScanStatus::ScanCompleted(1)
    );
    assert_eq!(decoder.render().unwrap().samples, expected.unwrap().samples);
    assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Complete);
    assert_eq!(decoder.warnings(), expected_warnings);
}

#[test]
fn mcu_suspension_rolls_back_entropy_until_actual_eof() {
    let mut data = gray_jpeg();
    data.truncate(data.len() - 3);
    let options = DecodeOptions::default();
    let (expected, expected_warnings) = decode_with_diagnostics(&data, options);
    let mut decoder = StreamingDecoder::with_mcu_suspension(options, data.len());
    for byte in &data {
        decoder.push(&[*byte]).unwrap();
        assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Suspended);
    }
    assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Suspended);
    assert!(decoder.warnings().is_empty());
    assert!(decoder.render_available().unwrap().is_none());
    decoder.finish_input();
    assert_eq!(
        decoder.advance_scan().unwrap(),
        ScanStatus::ScanCompleted(1)
    );
    assert_eq!(
        decoder.render_available().unwrap().unwrap().samples,
        expected.unwrap().samples
    );
    assert_eq!(decoder.advance_scan().unwrap(), ScanStatus::Complete);
    assert_eq!(decoder.warnings(), expected_warnings);
}

#[test]
fn scanline_overread_records_jpeg_warning() {
    let mut decoder = ScanlineDecoder::new(&gray_jpeg(), DecodeOptions::default(), None).unwrap();
    let mut rows = [0; 2];
    assert_eq!(decoder.read_scanlines(&mut []), 0);
    assert_eq!(decoder.read_scanlines(&mut rows), 1);
    assert_eq!(rows, [128, 0]);
    assert!(decoder.warnings().is_empty());
    assert_eq!(decoder.read_scanlines(&mut rows), 0);
    let warning = decoder.warnings()[0];
    assert_eq!(warning.kind, WarningKind::TooManyScanlines);
    assert_eq!(warning.kind.jpeg_code(), 126);
}

#[test]
fn arithmetic_and_lossless_suspend_and_complete_at_split_eoi() {
    use lx_jpeg::{
        encode_lossless, encode_rgb, ArithmeticConditioning, ColorSpace, EncodeOptions,
        LosslessSettings, Progression, RestartInterval,
    };
    let (width, height) = (19, 49);
    let rgb: Vec<_> = (0..width * height * 3)
        .map(|n| (n * 31 + n / 17) as u8)
        .collect();
    let arithmetic = encode_rgb(
        &rgb,
        width,
        height,
        &EncodeOptions {
            arithmetic: Some(ArithmeticConditioning::default()),
            progression: Progression::DefaultScript,
            restart: RestartInterval::Rows(2),
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let lossless = encode_lossless(
        &rgb,
        width,
        height,
        ColorSpace::Rgb,
        LosslessSettings {
            predictor: 7,
            point_transform: 1,
            ..LosslessSettings::default()
        },
        &EncodeOptions {
            restart: RestartInterval::Rows(2),
            ..EncodeOptions::default()
        },
    )
    .unwrap();

    for data in [arithmetic, lossless] {
        let options = DecodeOptions::default();
        let (reference, warnings) = decode_with_diagnostics(&data, options);
        for chunk in [1, 37] {
            let mut stream = StreamingDecoder::with_mcu_suspension(options, data.len());
            let mut saw_prefix = false;
            for bytes in data[..data.len() - 1].chunks(chunk) {
                stream.push(bytes).unwrap();
                while matches!(stream.advance_scan().unwrap(), ScanStatus::ScanCompleted(_)) {}
                assert_eq!(stream.advance_scan().unwrap(), ScanStatus::Suspended);
                if !saw_prefix {
                    saw_prefix = stream
                        .render_available()
                        .unwrap()
                        .is_some_and(|image| image.height < height as u32);
                }
            }
            assert!(saw_prefix);
            stream.push(&data[data.len() - 1..]).unwrap();
            while matches!(stream.advance_scan().unwrap(), ScanStatus::ScanCompleted(_)) {}
            assert_eq!(stream.advance_scan().unwrap(), ScanStatus::Complete);
            assert_eq!(
                stream.render().unwrap().samples,
                reference.as_ref().unwrap().samples
            );
            assert_eq!(stream.warnings(), warnings);
        }
    }
}
