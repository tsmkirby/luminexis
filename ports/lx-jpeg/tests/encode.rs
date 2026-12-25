use lx_jpeg::{
    decode, encode_lossless, encode_rgb, encode_rgb_rows, ColorSpace, DctMethod, DecodeOptions,
    EncodeOptions, ErrorKind,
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
fn rows_give_the_same_bytes_as_a_packed_picture() {
    for (width, height) in [(1, 1), (17, 15), (33, 49), (130, 97)] {
        let pixels: Vec<u8> = (0..width * height * 3).map(|i| (i * i * 31 % 251) as u8).collect();
        for sampling in [[1, 1], [2, 1], [1, 2], [2, 2], [4, 1], [1, 4], [3, 3]] {
            for (quality, method, smoothing, optimize_huffman) in [
                (95, DctMethod::Islow, 0, true),
                (100, DctMethod::Float, 0, true),
                (30, DctMethod::Ifast, 0, false),
                (70, DctMethod::Islow, 20, true),
            ] {
                let options = EncodeOptions {
                    quality,
                    dct_method: method,
                    smoothing,
                    optimize_huffman,
                    sampling: Some([sampling, [1, 1], [1, 1], [1, 1]]),
                    ..EncodeOptions::default()
                };
                let rows = encode_rgb_rows(width, height, &options, &|first, strip| {
                    strip.copy_from_slice(&pixels[first * width * 3..][..strip.len()]);
                }, &|count, job| {
                    // Any order, on more than one thread.
                    std::thread::scope(|scope| {
                        scope.spawn(|| (0..count).step_by(2).rev().for_each(job));
                        (1..count).step_by(2).for_each(job);
                    });
                });
                let packed = encode_rgb(&pixels, width, height, &options);
                assert!(rows == packed, "{width}x{height} {sampling:?} quality {quality}");
            }
        }
    }
}

/// Large enough for the entropy coder to split the scan between threads.
#[test]
fn a_split_scan_gives_the_same_bytes_as_a_serial_one() {
    let (width, height) = (1603, 1401);
    let mut seed = 1u32;
    let noise: Vec<u8> = (0..width * height * 3).map(|_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    }).collect();
    let smooth: Vec<u8> = (0..width * height * 3).map(|i| ((i / 3 % width) / 5 + i / (width * 3) / 7) as u8).collect();
    for pixels in [&noise, &smooth] {
        for sampling in [[1, 1], [2, 1], [2, 2]] {
            for (quality, restart) in [(95, RestartInterval::None), (100, RestartInterval::None), (95, RestartInterval::Rows(3))] {
                let options = EncodeOptions {
                    quality,
                    restart,
                    optimize_huffman: true,
                    sampling: Some([sampling, [1, 1], [1, 1], [1, 1]]),
                    ..EncodeOptions::default()
                };
                let rows = encode_rgb_rows(width, height, &options, &|first, strip| {
                    strip.copy_from_slice(&pixels[first * width * 3..][..strip.len()]);
                }, &|count, job| {
                    std::thread::scope(|scope| {
                        scope.spawn(|| (0..count).step_by(2).rev().for_each(job));
                        (1..count).step_by(2).for_each(job);
                    });
                });
                assert!(rows == encode_rgb(pixels, width, height, &options), "{sampling:?} quality {quality}");
            }
        }
    }
}

#[test]
fn a_skipped_strip_is_an_error() {
    let result = encode_rgb_rows(8, 40, &EncodeOptions::default(), &|_, _| {}, &|count, job| {
        (1..count).for_each(job);
    });
    assert_eq!(result.unwrap_err().kind, ErrorKind::ResourceLimit);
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
