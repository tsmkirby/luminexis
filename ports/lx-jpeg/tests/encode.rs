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

#[test]
fn scanline_destination_retries_without_repeating_bytes() {
    use lx_jpeg::{ScanlineEncoder, ScanlineEncoding};
    use std::io::{self, Write};

    #[derive(Default)]
    struct Destination {
        bytes: Vec<u8>,
        interrupted: bool,
    }

    impl Write for Destination {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if !self.bytes.is_empty() && !self.interrupted {
                self.interrupted = true;
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let count = data.len().min(17);
            self.bytes.extend_from_slice(&data[..count]);
            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut encoder = ScanlineEncoder::start(
        1,
        2,
        ColorSpace::Rgb,
        ScanlineEncoding::Dct8,
        &EncodeOptions::default(),
    )
    .unwrap();
    encoder.start_marker(0xfe, 4).unwrap();
    encoder.write_marker_bytes(b"ab").unwrap();
    assert_eq!(
        encoder.write_scanlines(&[&[1, 2, 3]]).unwrap_err().kind,
        ErrorKind::InvalidMarker
    );
    assert_eq!(
        encoder.write_marker_bytes(b"xyz").unwrap_err().kind,
        ErrorKind::InvalidMarker
    );
    encoder.write_marker_bytes(b"cd").unwrap();
    assert_eq!(encoder.write_scanlines(&[&[1, 2, 3, 99]]).unwrap(), 1);
    assert_eq!(
        encoder.finish(false).unwrap_err().kind,
        ErrorKind::InvalidFrame
    );
    assert_eq!(encoder.write_scanlines(&[&[4, 5, 6], &[]]).unwrap(), 1);
    assert_eq!(encoder.next_scanline(), 2);

    let reference = encode_rgb(
        &[1, 2, 3, 4, 5, 6],
        1,
        2,
        &EncodeOptions {
            markers: &[Marker {
                code: 0xfe,
                payload: b"abcd",
            }],
            ..EncodeOptions::default()
        },
    )
    .unwrap();
    let mut destination = encoder.finish_to(false, Destination::default()).unwrap();
    assert_eq!(
        destination.flush().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    destination.flush().unwrap();
    destination.flush().unwrap();
    assert_eq!(destination.into_inner().bytes, reference);
}
