use super::*;
use sha2::{Digest, Sha256};
use std::{io::BufReader, sync::atomic::AtomicBool};

fn scratch() -> tempfile::TempDir {
    crate::test_support::scratch("export-")
}

fn hash(path: &Path) -> Vec<u8> {
    Sha256::digest(fs::read(path).unwrap()).to_vec()
}

#[test]
fn iptc_is_written_in_each_container_only_in_all_mode() {
    let folder = scratch();
    let source = folder.path().join("original.jpg");
    let iim = b"\x1c\x02\x78\x00\x11Synthetic caption\x1c\x02\x19\x00\x05zebra\x1c\x02\x19\x00\x05apple\x1c\x02\x05\x00\x0fSynthetic title";
    let resource = [b"8BIM\x04\x04\0\0\0\0\0\x3e".as_slice(), iim].concat();
    let app13 = [b"Photoshop 3.0\0".as_slice(), &resource].concat();
    fs::write(
        &source,
        [b"\xff\xd8\xff\xed\x00\x5a".as_slice(), &app13, b"\xff\xd9"].concat(),
    )
    .unwrap();
    let before = hash(&source);
    let image = ImageF32 {
        w: 1,
        h: 1,
        channels: 4,
        data: vec![0.5; 4],
    };
    let icc = lx_cms::Profile::srgb().rgb_bytes().unwrap();
    let mut settings = Settings {
        destination: folder.path().into(),
        ..Settings::default()
    };
    let format_list = [
        Format::Jpeg {
            quality: 95,
            subsampling: JpegSubsampling::S444,
        },
        Format::Tiff {
            depth: TiffDepth::Eight,
            compression: TiffCompression::None,
        },
        Format::Png { sixteen_bit: false },
    ];
    for format in format_list {
        settings.format = format;
        for mode in [
            MetadataMode::All,
            MetadataMode::CopyrightAndContact,
            MetadataMode::None,
        ] {
            settings.metadata = mode;
            let output = publish(
                &image,
                &icc,
                &settings,
                &Metadata::default(),
                &source,
                1,
                &AtomicBool::new(false),
            )
            .unwrap();
            let present = match format {
                Format::Jpeg { .. } => fs::read(output)
                    .unwrap()
                    .windows(app13.len())
                    .any(|bytes| bytes == app13),
                Format::Tiff { .. } => {
                    let mut decoder = tiff::decoder::Decoder::new(BufReader::new(
                        fs::File::open(output).unwrap(),
                    ))
                    .unwrap();
                    if let Ok(words) = decoder.get_tag_u32_vec(tiff::tags::Tag::Unknown(33723)) {
                        assert_eq!(
                            words
                                .into_iter()
                                .flat_map(u32::to_le_bytes)
                                .collect::<Vec<_>>(),
                            [iim.as_slice(), &[0, 0]].concat()
                        );
                        true
                    } else {
                        false
                    }
                }
                Format::Png { .. } => {
                    let reader = png::Decoder::new(fs::File::open(output).unwrap())
                        .read_info()
                        .unwrap();
                    reader.info().compressed_latin1_text.iter().any(|chunk| {
                        chunk.keyword == "Raw profile type iptc" && chunk.get_text().unwrap()
                            == concat!(
                                "\niptc\n      74\n",
                                "3842494d040400000000003e1c0278001153796e7468657469632063617074696f6e1c02\n",
                                "1900057a656272611c021900056170706c651c0205000f53796e74686574696320746974\n",
                                "6c65\n",
                            )
                    })
                }
            };
            assert_eq!(present, mode == MetadataMode::All);
        }
    }
    assert_eq!(hash(&source), before);
}

#[test]
fn camera_exif_respects_metadata_modes() {
    use exif::{Exif, Ifd, Value};
    use image::ImageDecoder;

    let folder = scratch();
    let source = folder.path().join("camera.tif");
    let original = Exif {
        image: Ifd::from([(
            0x010f,
            Value {
                kind: 2,
                bytes: b"Camera maker\0".to_vec(),
            },
        )]),
        interop: Ifd::new(),
        photo: Ifd::from([
            (
                0x829a,
                Value {
                    kind: 5,
                    bytes: [1u32, 125].into_iter().flat_map(u32::to_ne_bytes).collect(),
                },
            ),
            (
                0x927c,
                Value {
                    kind: 7,
                    bytes: b"Private maker note".to_vec(),
                },
            ),
        ]),
        gps: Ifd::from([(
            1,
            Value {
                kind: 2,
                bytes: b"N\0".to_vec(),
            },
        )]),
    }
    .packet(true);
    fs::write(&source, original).unwrap();
    let before = hash(&source);
    let metadata = Metadata {
        creator: "Photographer".into(),
        ..Metadata::default()
    };
    let icc = icc::builtin(
        lx_op_colorout::ProfileType::Srgb,
        "2026-12-20T23:55:20Z".parse().unwrap(),
    )
    .unwrap();
    let image = ImageF32 {
        w: 1,
        h: 1,
        channels: 4,
        data: vec![0.5, 0.5, 0.5, 0.0],
    };
    let mut settings = Settings {
        destination: folder.path().into(),
        format: Format::Jpeg {
            quality: 95,
            subsampling: JpegSubsampling::S444,
        },
        strip_gps: true,
        ..Settings::default()
    };
    for mode in [
        MetadataMode::All,
        MetadataMode::CopyrightAndContact,
        MetadataMode::None,
    ] {
        settings.metadata = mode;
        let output = publish(
            &image,
            &icc,
            &settings,
            &metadata,
            &source,
            1,
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut jpeg =
            image::codecs::jpeg::JpegDecoder::new(BufReader::new(fs::File::open(output).unwrap()))
                .unwrap();
        let packet = jpeg.exif_metadata().unwrap();
        assert_eq!(jpeg.icc_profile().unwrap().as_deref(), Some(icc.as_slice()));
        if mode == MetadataMode::None {
            assert!(packet.is_none());
            continue;
        }
        let packet = packet.unwrap();
        assert!(packet.windows(12).any(|bytes| bytes == b"Photographer"));
        assert_eq!(
            packet.windows(12).any(|bytes| bytes == b"Camera maker"),
            mode == MetadataMode::All
        );
        assert_eq!(
            packet
                .windows(18)
                .any(|bytes| bytes == b"Private maker note"),
            mode == MetadataMode::All
        );
        assert!(
            !packet
                .windows(2)
                .any(|bytes| bytes == exif::GPS.to_le_bytes())
        );
    }
    assert_eq!(hash(&source), before);
}

#[test]
fn png_uses_darktable_compression_not_fast() {
    // darktable's PNG writer leaves libpng at its default deflate level with Sub
    // filtering. The previous Fast/fdeflate setting produced files 21.9% larger
    // than darktable on a 24 MP export, so guard the setting through file size.
    let folder = scratch();
    let source = folder.path().join("gradient.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let (w, h) = (512u32, 384u32);
    let image = ImageF32 {
        w,
        h,
        channels: 4,
        data: (0..w * h)
            .flat_map(|i| {
                let x = (i % w) as f32 / w as f32;
                let y = (i / w) as f32 / h as f32;
                [x * 0.8 + y * 0.1, y * 0.7, (x + y) * 0.4, 0.0]
            })
            .collect(),
    };
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let cancelled = AtomicBool::new(false);
    let settings = Settings {
        destination: folder.path().into(),
        format: Format::Png { sixteen_bit: false },
        metadata: MetadataMode::None,
        ..Settings::default()
    };
    let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &cancelled)
        .unwrap();
    let ours = fs::metadata(&output).unwrap().len();
    // Same pixels through the Fast/fdeflate setting the encoder used before.
    let rgb = super::encode::pack_rgb8(&image);
    let mut fast = Vec::new();
    let mut encoder = png::Encoder::new(&mut fast, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rgb).unwrap();
    writer.finish().unwrap();
    assert!(
        (ours as f64) < fast.len() as f64 * 0.9,
        "PNG {ours} bytes vs {} at the Fast setting: compression setting regressed",
        fast.len()
    );
    assert_eq!(before, hash(&source));
}

/// One gradient-and-noise frame of the requested size, the kind of data the
/// block splitter has to handle: smooth runs across the block boundary and
/// incompressible noise inside it.
fn sample_image(w: u32, h: u32) -> ImageF32 {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    ImageF32 {
        w,
        h,
        channels: 4,
        data: (0..w * h)
            .flat_map(|i| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let noise = (state >> 56) as f32 / 255.0 / 64.0;
                let x = (i % w) as f32 / w as f32;
                let y = (i / w) as f32 / h as f32;
                [
                    (x * 0.8 + y * 0.1 + noise).clamp(0.0, 1.0),
                    (y * 0.7 + noise).clamp(0.0, 1.0),
                    ((x + y) * 0.4 + noise).clamp(0.0, 1.0),
                    0.0,
                ]
            })
            .collect(),
    }
}

/// The pixels a PNG file decodes to, through the `png` crate.
fn decode_png(path: &Path) -> (u32, u32, png::BitDepth, Vec<u8>) {
    let decoder = png::Decoder::new(fs::File::open(path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut bytes = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut bytes).unwrap();
    bytes.truncate(frame.buffer_size());
    (frame.width, frame.height, frame.bit_depth, bytes)
}

/// The same pixels through a second, independent decoder: libpng as darktable
/// itself is built against, called through a tiny C shim compiled on demand.
/// Returns `None` when no C toolchain is available, so the test never blocks a
/// machine that has none; the `png` crate check above still runs there.
/// `P834_REQUIRE_LIBPNG=1` turns a missing toolchain into a failure.
fn decode_with_libpng(path: &Path) -> Option<(u32, u32, u16, Vec<u8>)> {
    let folder = scratch();
    let shim = folder.path().join("libpng_decode.c");
    fs::write(&shim, LIBPNG_SHIM).unwrap();
    let exe = folder.path().join("libpng_decode.exe");
    // The toolchain that ships with the Python the gates use; `CC` overrides it.
    let compiler = std::env::var_os("CC").unwrap_or_else(|| {
        let bundled = std::path::Path::new(r"C:\msys64\ucrt64\bin\gcc.exe");
        if bundled.is_file() {
            bundled.as_os_str().to_owned()
        } else {
            "gcc".into()
        }
    });
    let include = std::path::Path::new(r"C:\msys64\ucrt64\include");
    let library = std::path::Path::new(r"C:\msys64\ucrt64\lib");
    // gcc's own helper programs (`cc1`, `collect2`) live beside it and are found
    // through PATH, not through the executable's directory.
    let tool_path = match compiler.as_os_str().to_str().and_then(|text| {
        std::path::Path::new(text).parent()
    }) {
        Some(bin) => format!("{};{}", bin.display(), std::env::var("PATH").unwrap_or_default()),
        None => std::env::var("PATH").unwrap_or_default(),
    };
    let mut command = std::process::Command::new(&compiler);
    command.env("PATH", &tool_path);
    command.args(["-O1", "-o"]).arg(&exe).arg(&shim);
    if include.is_dir() {
        command.arg(format!("-I{}", include.display()));
    }
    // Libraries come after the source that needs them.
    command.args(["-lpng16", "-lz"]);
    if library.is_dir() {
        command.arg(format!("-L{}", library.display()));
    }
    let built = command
        .env("TMP", folder.path())
        .env("TEMP", folder.path())
        .env("TMPDIR", folder.path())
        .output();
    let built = match built {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            let message = String::from_utf8_lossy(&output.stderr);
            eprintln!("libpng decoder unavailable: {}", message.trim());
            if std::env::var_os("P834_REQUIRE_LIBPNG").is_some() {
                panic!("libpng decoder could not be built: {}", message.trim());
            }
            return None;
        }
        Err(error) => {
            eprintln!("libpng decoder unavailable: {error}");
            if std::env::var_os("P834_REQUIRE_LIBPNG").is_some() {
                panic!("libpng decoder could not be built: {error}");
            }
            return None;
        }
    };
    assert!(built.status.success());
    let raw = folder.path().join("decoded.raw");
    let status = std::process::Command::new(&exe)
        .arg(&path)
        .arg(&raw)
        .env("PATH", &tool_path)
        .status()
        .expect("run the libpng decoder");
    assert!(status.success(), "libpng could not decode {path:?}");
    let bytes = fs::read(&raw).unwrap();
    // Header: width, height, bit depth, then the packed samples.
    let width = u32::from_le_bytes(bytes[..4].try_into().unwrap());
    let height = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let depth = u16::from_le_bytes(bytes[8..10].try_into().unwrap());
    Some((width, height, depth, bytes[12..].to_vec()))
}

/// A minimal libpng reader: writes width, height, bit depth, two padding bytes
/// and the RGB samples in the file's own byte order.
const LIBPNG_SHIM: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <png.h>
int main(int argc, char **argv) {
  if (argc < 3) return 2;
  FILE *in = fopen(argv[1], "rb");
  if (!in) return 3;
  png_structp png = png_create_read_struct(PNG_LIBPNG_VER_STRING, NULL, NULL, NULL);
  png_infop info = png_create_info_struct(png);
  if (!png || !info) return 4;
  if (setjmp(png_jmpbuf(png))) return 5;
  png_init_io(png, in);
  png_read_info(png, info);
  png_uint_32 width = png_get_image_width(png, info);
  png_uint_32 height = png_get_image_height(png, info);
  int depth = png_get_bit_depth(png, info);
  int color = png_get_color_type(png, info);
  if (color != PNG_COLOR_TYPE_RGB) return 6;
  size_t row = (size_t)width * 3 * (size_t)(depth / 8);
  png_bytep *rows = malloc(sizeof(png_bytep) * height);
  for (png_uint_32 y = 0; y < height; y++) rows[y] = malloc(row);
  png_read_image(png, rows);
  FILE *out = fopen(argv[2], "wb");
  if (!out) return 7;
  fwrite(&width, 4, 1, out);
  fwrite(&height, 4, 1, out);
  fwrite(&depth, 2, 1, out);
  fwrite("\0\0", 2, 1, out);
  for (png_uint_32 y = 0; y < height; y++) fwrite(rows[y], 1, row, out);
  fclose(out);
  return 0;
}
"#;

/// Every size the block splitter has to handle, at both depths, decoded by the
/// `png` crate and by libpng, pixel for pixel against the source.
#[test]
fn png_round_trips_at_every_size_and_depth() {
    let _quiet = crate::heavy_test();
    let folder = scratch();
    let source = folder.path().join("roundtrip.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let cancelled = AtomicBool::new(false);
    // 1x1, an image far smaller than one block, an odd width, and one large
    // enough to span several blocks (6032 * 3 * 8 bytes per row).
    for (w, h) in [(1u32, 1u32), (3, 2), (7, 5), (601, 43), (6032, 17)] {
        let image = sample_image(w, h);
        for sixteen_bit in [false, true] {
            let settings = Settings {
                destination: folder.path().into(),
                format: Format::Png { sixteen_bit },
                metadata: MetadataMode::None,
                filename: format!("rt-{w}x{h}-{sixteen_bit}"),
                ..Settings::default()
            };
            let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &cancelled)
                .unwrap();
            let expected = if sixteen_bit {
                super::encode::pack_rgb16_be(&image)
            } else {
                super::encode::pack_rgb8(&image)
            };
            let (dw, dh, depth, bytes) = decode_png(&output);
            assert_eq!((dw, dh), (w, h), "{w}x{h} sixteen={sixteen_bit}");
            assert_eq!(depth, if sixteen_bit { png::BitDepth::Sixteen } else { png::BitDepth::Eight });
            assert_eq!(bytes, expected, "{w}x{h} sixteen={sixteen_bit}: png crate pixels");

            if let Some((lw, lh, ldepth, lbytes)) = decode_with_libpng(&output) {
                assert_eq!((lw, lh), (w, h), "libpng {w}x{h}");
                assert_eq!(ldepth, if sixteen_bit { 16 } else { 8 }, "libpng depth {w}x{h}");
                assert_eq!(lbytes, expected, "libpng pixels {w}x{h} sixteen={sixteen_bit}");
            }
        }
    }
    assert_eq!(before, hash(&source));
}

/// The same pixels must come out byte for byte at any thread count: the block
/// boundaries are fixed, so the pool width cannot change the stream.
#[test]
fn png_output_is_identical_at_every_thread_count() {
    let _quiet = crate::heavy_test();
    let folder = scratch();
    let source = folder.path().join("threads.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let cancelled = AtomicBool::new(false);
    let image = sample_image(3001, 199);
    let mut streams = Vec::new();
    // `LX_THREADS` is read on every call, so one process can sweep it.
    for threads in ["1", "2", "7", "32"] {
        // SAFETY: this test owns the process; no other test reads the variable.
        unsafe { std::env::set_var("LX_THREADS", threads) };
        let settings = Settings {
            destination: folder.path().into(),
            format: Format::Png { sixteen_bit: true },
            metadata: MetadataMode::None,
            filename: format!("threads-{threads}"),
            ..Settings::default()
        };
        let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &cancelled)
            .unwrap();
        streams.push((threads, fs::read(&output).unwrap()));
    }
    // SAFETY: as above.
    unsafe { std::env::remove_var("LX_THREADS") };
    let (first_threads, first) = &streams[0];
    for (threads, bytes) in &streams[1..] {
        assert_eq!(
            bytes, first,
            "PNG differs between {first_threads} and {threads} threads"
        );
    }
    assert_eq!(before, hash(&source));
}

/// A cancel before the encoder starts leaves no file, and the PNG writer checks
/// again after filtering.
#[test]
fn cancelled_png_leaves_no_file() {
    let folder = scratch();
    let source = folder.path().join("cancel.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let image = sample_image(400, 300);
    let settings = Settings {
        destination: folder.path().into(),
        format: Format::Png { sixteen_bit: false },
        metadata: MetadataMode::None,
        ..Settings::default()
    };
    assert!(
        publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &AtomicBool::new(true))
            .is_err()
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    assert_eq!(before, hash(&source));
}

/// Compressed TIFF must decode to the source pixels: the horizontal predictor
/// is an encoding detail, not a change to the samples.
#[test]
fn compressed_tiff_round_trips_with_the_predictor() {    let folder = scratch();
    let source = folder.path().join("tiff.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let cancelled = AtomicBool::new(false);
    for (w, h) in [(1u32, 1u32), (5, 3), (6032, 3)] {
        let image = sample_image(w, h);
        for (depth, compression) in [
            (TiffDepth::Eight, TiffCompression::Deflate),
            (TiffDepth::Sixteen, TiffCompression::Deflate),
            (TiffDepth::Float, TiffCompression::Deflate),
            (TiffDepth::Eight, TiffCompression::Lzw),
        ] {
            let settings = Settings {
                destination: folder.path().into(),
                format: Format::Tiff { depth, compression },
                metadata: MetadataMode::None,
                filename: format!("tiff-{w}x{h}-{depth:?}-{compression:?}"),
                ..Settings::default()
            };
            let output =
                publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &cancelled)
                    .unwrap();
            let mut reader = tiff::decoder::Decoder::new(BufReader::new(
                fs::File::open(&output).unwrap(),
            ))
            .unwrap();
            use tiff::decoder::DecodingResult::*;
            let decoded = reader.read_image().unwrap();
            let expected: Vec<f32> = image
                .data
                .chunks_exact(4)
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect();
            match (depth, decoded) {
                (TiffDepth::Eight, U8(data)) => {
                    let want: Vec<u8> = expected.iter().map(|v| super::encode::u8_sample(*v)).collect();
                    assert_eq!(data, want, "{w}x{h} 8-bit");
                }
                (TiffDepth::Sixteen, U16(data)) => {
                    let want: Vec<u16> =
                        expected.iter().map(|v| super::encode::u16_sample(*v)).collect();
                    assert_eq!(data, want, "{w}x{h} 16-bit");
                }
                (TiffDepth::Float, F32(data)) => {
                    assert_eq!(data.len(), expected.len(), "{w}x{h} float");
                    for (a, b) in data.iter().zip(&expected) {
                        assert_eq!(a.to_bits(), b.to_bits(), "{w}x{h} float");
                    }
                }
                (depth, _) => panic!("unexpected TIFF sample type for {depth:?}"),
            }
        }
    }
    assert_eq!(before, hash(&source));
}

#[test]
fn oversized_maker_note_still_exports_a_jpeg() {
    use exif::{Exif, Ifd, Value};
    use image::ImageDecoder;

    // A Pentax 645D, Phase One and Leaf source each carry a verbatim maker note
    // far larger than a JPEG APP1 segment. darktable rewrites the note through
    // Exiv2 and exports; the export must not fail on a note that cannot fit.
    let folder = scratch();
    let source = folder.path().join("pentax.pef");
    let note = vec![0x5au8; 102_400];
    fs::write(
        &source,
        Exif {
            image: Ifd::from([(
                0x010f,
                Value {
                    kind: 2,
                    bytes: b"PENTAX\0".to_vec(),
                },
            )]),
            interop: Ifd::new(),
            photo: Ifd::from([
                (0x927c, Value { kind: 7, bytes: note.clone() }),
                (
                    0x829a,
                    Value {
                        kind: 5,
                        bytes: [1u32, 125].into_iter().flat_map(u32::to_ne_bytes).collect(),
                    },
                ),
            ]),
            gps: Ifd::new(),
        }
        .packet(true),
    )
    .unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let image = ImageF32 {
        w: 8,
        h: 8,
        channels: 4,
        data: vec![0.25; 8 * 8 * 4],
    };
    let mut settings = Settings {
        destination: folder.path().into(),
        format: Format::Jpeg {
            quality: 95,
            subsampling: JpegSubsampling::S444,
        },
        ..Settings::default()
    };
    for mode in [MetadataMode::All, MetadataMode::None] {
        settings.metadata = mode;
        let output = publish(
            &image,
            &icc,
            &settings,
            &Metadata::default(),
            &source,
            1,
            &AtomicBool::new(false),
        )
        .unwrap();
        let encoded = fs::read(&output).unwrap();
        assert_eq!(&encoded[..2], b"\xff\xd8");
        // Every APP1 segment is at most 65,533 bytes including its length field.
        let mut pos = 2;
        let mut exif_segments = 0;
        while encoded[pos] == 0xff && encoded[pos + 1] != 0xda {
            let length = usize::from(u16::from_be_bytes([encoded[pos + 2], encoded[pos + 3]]));
            assert!(length <= 65_535, "APPn length {length}");
            if encoded[pos + 1] == 0xe1 && encoded[pos + 4..pos + 10] == *b"Exif\0\0" {
                exif_segments += 1;
            }
            pos += 2 + length;
        }
        assert_eq!(exif_segments, usize::from(mode == MetadataMode::All));
        let mut jpeg =
            image::codecs::jpeg::JpegDecoder::new(BufReader::new(fs::File::open(&output).unwrap()))
                .unwrap();
        assert_eq!(jpeg.dimensions(), (8, 8));
        if mode == MetadataMode::All {
            let packet = jpeg.exif_metadata().unwrap().unwrap();
            // The rest of the camera metadata survives; only the note is dropped.
            assert!(packet.windows(7).any(|bytes| bytes == b"PENTAX\0"));
            assert!(!packet.windows(64).any(|bytes| bytes.iter().all(|b| *b == 0x5a)));
        }
    }
    assert_eq!(hash(&source), before);
}

/// Compressed TIFF keeps darktable's two settings that decide its size: the
/// horizontal predictor, and strips wide enough for deflate to see across rows.
/// Losing either one puts the file back above darktable's.
#[test]
fn compressed_tiff_keeps_the_predictor_and_wide_strips() {
    let folder = scratch();
    let source = folder.path().join("tiff-tags.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let image = sample_image(512, 64);
    let settings = Settings {
        destination: folder.path().into(),
        format: Format::Tiff {
            depth: TiffDepth::Sixteen,
            compression: TiffCompression::Deflate,
        },
        metadata: MetadataMode::None,
        ..Settings::default()
    };
    let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &AtomicBool::new(false))
        .unwrap();
    let mut reader =
        tiff::decoder::Decoder::new(BufReader::new(fs::File::open(&output).unwrap())).unwrap();
    assert_eq!(
        reader.get_tag_u16_vec(tiff::tags::Tag::Predictor).unwrap(),
        [2],
        "deflate TIFF must carry the horizontal predictor (darktable's default)"
    );
    let rows = reader
        .get_tag_u32_vec(tiff::tags::Tag::RowsPerStrip)
        .unwrap()[0];
    assert!(
        rows > 1,
        "one row per strip costs 2-3% of the file; darktable's own default is one row but its \
         predictor is what we are matching, so wide strips recover the rest"
    );
    // Float TIFF keeps the integer predictor off: it would be a lie about the samples.
    let settings = Settings {
        format: Format::Tiff {
            depth: TiffDepth::Float,
            compression: TiffCompression::Deflate,
        },
        ..settings
    };
    let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &AtomicBool::new(false))
        .unwrap();
    let mut reader =
        tiff::decoder::Decoder::new(BufReader::new(fs::File::open(&output).unwrap())).unwrap();
    assert!(
        reader.get_tag_u16_vec(tiff::tags::Tag::Predictor).is_err()
            || reader.get_tag_u16_vec(tiff::tags::Tag::Predictor).unwrap() == [1],
        "float TIFF must not claim the integer predictor"
    );
    assert_eq!(before, hash(&source));
}

#[test]
fn catalogue_gps_replaces_and_can_remove_camera_gps() {
    use exif::{Exif, Ifd, Value};
    let folder = scratch();
    let source = folder.path().join("source.tif");
    fs::write(
        &source,
        Exif {
            image: Ifd::from([(
                0x010f,
                Value {
                    kind: 2,
                    bytes: b"Maker\0".to_vec(),
                },
            )]),
            photo: Ifd::new(),
            gps: Ifd::from([(
                1,
                Value {
                    kind: 2,
                    bytes: b"N\0".to_vec(),
                },
            )]),
            interop: Ifd::new(),
        }
        .packet(true),
    )
    .unwrap();
    let before = hash(&source);
    let mut metadata = Metadata {
        gps: Some((-12.5, 45.25)),
        gps_override: true,
        ..Default::default()
    };
    let mut settings = Settings::default();
    let export = |settings: &Settings, metadata: &Metadata| {
        Exif::from_source(&source, settings, metadata, 1, 1)
            .unwrap()
            .gps
    };
    let gps = export(&settings, &metadata);
    assert_eq!(gps[&1].bytes, b"S\0");
    assert_eq!(gps[&3].bytes, b"E\0");
    assert_eq!(
        gps[&2].bytes,
        [12u32, 1, 30, 1, 0, 1_000_000]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect::<Vec<_>>()
    );
    settings.strip_gps = true;
    assert!(export(&settings, &metadata).is_empty());
    settings.strip_gps = false;
    metadata.gps = None;
    assert!(export(&settings, &metadata).is_empty());
    assert_eq!(hash(&source), before);
}

#[test]
fn encode_readback_and_preserve_source() {
    let folder = scratch();
    let source = folder.path().join("source.tif");
    fs::write(&source, b"keep these source bytes").unwrap();
    let before = hash(&source);
    let float = [-0.125, 0.5, 1.125, 0.0, 0.75, 0.25, -0.0, 0.0];
    let image = ImageF32 {
        w: 2,
        h: 1,
        channels: 4,
        data: float.to_vec(),
    };
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    let metadata = Metadata {
        creator: "A & B".into(),
        copyright: "2026 LUMINEXIS".into(),
        rating: Some(4),
        label: Some("green".into()),
        keywords: vec!["ice < snow".into()],
        gps: Some((25.0, 24.0)),
        people: vec!["Private Person".into()],
        ..Metadata::default()
    };
    let mut settings = Settings {
        destination: folder.path().into(),
        strip_gps: true,
        strip_people: true,
        ..Settings::default()
    };
    let cancel = AtomicBool::new(false);
    for depth in [TiffDepth::Eight, TiffDepth::Sixteen, TiffDepth::Float] {
        for compression in [
            TiffCompression::None,
            TiffCompression::Deflate,
            TiffCompression::Lzw,
        ] {
            settings.format = Format::Tiff { depth, compression };
            let out = publish(&image, &icc, &settings, &metadata, &source, 1, &cancel).unwrap();
            assert_ne!(out, source);
            assert_eq!(before, hash(&source));
            let mut reader =
                tiff::decoder::Decoder::new(BufReader::new(fs::File::open(&out).unwrap())).unwrap();
            let document_name = std::path::absolute(&out)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            #[cfg(windows)]
            let document_name = document_name.replace('\\', "/");
            assert_eq!(
                reader
                    .get_tag_ascii_string(tiff::tags::Tag::Unknown(269))
                    .unwrap(),
                document_name,
            );
            assert_eq!(
                reader.get_tag_u8_vec(tiff::tags::Tag::IccProfile).unwrap(),
                icc
            );
            let xmp = reader
                .get_tag_u8_vec(tiff::tags::Tag::Unknown(700))
                .unwrap();
            let xmp = String::from_utf8(xmp).unwrap();
            assert!(xmp.contains("A &amp; B") && xmp.contains("ice &lt; snow"));
            assert!(
                xmp.contains("<xmp:Rating>4</xmp:Rating>")
                    && xmp.contains("<xmp:Label>green</xmp:Label>")
            );
            assert!(!xmp.contains("GPSLatitude") && !xmp.contains("Private Person"));
            use tiff::decoder::DecodingResult::*;
            match (depth, reader.read_image().unwrap()) {
                (TiffDepth::Eight, U8(data)) => assert_eq!(data, [0, 128, 255, 191, 64, 0]),
                (TiffDepth::Sixteen, U16(data)) => {
                    assert_eq!(data, [0, 32768, 65535, 49151, 16384, 0])
                }
                (TiffDepth::Float, F32(data)) => {
                    let expected = [float[0], float[1], float[2], float[4], float[5], float[6]];
                    assert_eq!(
                        data.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                        expected.map(f32::to_bits)
                    );
                }
                (_, _) => panic!("Unexpected TIFF sample type"),
            }
        }
    }
    for sixteen_bit in [false, true] {
        settings.format = Format::Png { sixteen_bit };
        let out = publish(&image, &icc, &settings, &metadata, &source, 1, &cancel).unwrap();
        let mut reader = png::Decoder::new(fs::File::open(out).unwrap())
            .read_info()
            .unwrap();
        let mut bytes = vec![0; reader.output_buffer_size()];
        reader.next_frame(&mut bytes).unwrap();
        assert_eq!(reader.info().icc_profile.as_deref(), Some(icc.as_slice()));
        assert!(!reader.info().utf8_text.is_empty());
        if sixteen_bit {
            assert_eq!(bytes, [0, 0, 128, 0, 255, 255, 191, 255, 64, 0, 0, 0]);
        } else {
            assert_eq!(bytes, [0, 128, 255, 191, 64, 0]);
        }
        assert_eq!(before, hash(&source));
    }
    settings.format = Format::Jpeg {
        quality: 100,
        subsampling: JpegSubsampling::Auto,
    };
    let out = publish(&image, &icc, &settings, &metadata, &source, 1, &cancel).unwrap();
    use image::ImageDecoder;
    let encoded = fs::read(&out).unwrap();
    assert_eq!(&encoded[..2], b"\xff\xd8");
    let mut offset = 2;
    for (marker, prefix) in [
        (0xe0, &b"JFIF\0\x01\x01\x01\x01\x2c\x01\x2c\0\0"[..]),
        (0xe1, &b"Exif\0\0"[..]),
        (0xe1, &b"http://ns.adobe.com/xap/1.0/\0"[..]),
        (0xe2, &b"ICC_PROFILE\0\x01\x01"[..]),
    ] {
        assert_eq!(&encoded[offset..offset + 2], &[0xff, marker]);
        let length = u16::from_be_bytes([encoded[offset + 2], encoded[offset + 3]]);
        let end = offset + 2 + usize::from(length);
        assert!(encoded[offset + 4..end].starts_with(prefix));
        offset = end;
    }
    let mut jpeg =
        image::codecs::jpeg::JpegDecoder::new(BufReader::new(fs::File::open(out).unwrap()))
            .unwrap();
    assert_eq!(jpeg.dimensions(), (2, 1));
    assert_eq!(jpeg.icc_profile().unwrap().unwrap(), icc);
    assert!(
        jpeg.exif_metadata()
            .unwrap()
            .unwrap()
            .starts_with(b"II\x2a\x00")
    );
    let mut bytes = vec![0; jpeg.total_bytes() as usize];
    jpeg.read_image(&mut bytes).unwrap();
    assert_eq!(before, hash(&source));
    assert!(!source.with_extension("tif.xmp").exists());
}

#[test]
fn cancelled_export_leaves_original_and_directory_unchanged() {
    let folder = scratch();
    let source = folder.path().join("original.jpg");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let settings = Settings {
        destination: folder.path().into(),
        ..Settings::default()
    };
    let image = ImageF32 {
        w: 1,
        h: 1,
        channels: 4,
        data: vec![0.0; 4],
    };
    let icc = lx_cms::Profile::darktable_srgb_output()
        .rgb_bytes()
        .unwrap();
    assert!(
        publish(
            &image,
            &icc,
            &settings,
            &Metadata::default(),
            &source,
            1,
            &AtomicBool::new(true)
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    assert_eq!(before, hash(&source));
}

#[test]
fn templates_preferences_and_sizes_round_trip() {
    let folder = scratch();
    let source = folder.path().join("trip.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let metadata = Metadata {
        rating: Some(3),
        ..Metadata::default()
    };
    assert_eq!(
        expand_name("../{original}_{sequence}_{rating}", &source, &metadata, 12).unwrap(),
        "_trip_012_3"
    );
    assert_eq!(
        expand_name("CON.jpg", &source, &metadata, 12).unwrap(),
        "_CON.jpg"
    );
    assert!(expand_name("{invalid}", &source, &metadata, 1).is_err());
    assert_eq!(
        Size::Fit(2000, 2000).dimensions(6000, 4000, true).unwrap(),
        (2000, 1333, 1.0 / 3.0)
    );
    assert_eq!(
        Size::LongEdge(10000).dimensions(6000, 4000, true).unwrap(),
        (6000, 4000, 1.0)
    );
    assert!(
        Size::Percent(f64::NAN)
            .dimensions(6000, 4000, true)
            .is_err()
    );
    let settings = built_in_presets()[2].1.clone();
    let path = folder.path().join("export.json");
    let mut preferences = Preferences::default();
    assert_eq!(
        serde_json::from_str::<Format>(r#"{"Jpeg":{"quality":87}}"#).unwrap(),
        Format::Jpeg {
            quality: 87,
            subsampling: JpegSubsampling::Auto,
        }
    );
    let jpeg = Settings {
        format: Format::Jpeg {
            quality: 87,
            subsampling: JpegSubsampling::S440,
        },
        ..Settings::default()
    };
    preferences
        .presets
        .insert("JPEG 4:4:0".into(), jpeg.clone());
    preferences
        .presets
        .insert("My archive".into(), settings.clone());
    preferences.save(&path).unwrap();
    preferences.previous = Some(settings.clone());
    preferences.save(&path).unwrap();
    let loaded = Preferences::load(&path).unwrap();
    assert_eq!(loaded.previous, Some(settings.clone()));
    assert_eq!(loaded.presets["My archive"], settings);
    assert_eq!(loaded.presets["JPEG 4:4:0"], jpeg);
    assert_eq!(before, hash(&source));
}

#[test]
fn finishing_applies_all_output_profiles_and_sharpening() {
    let folder = scratch();
    let source = folder.path().join("original.nef");
    fs::write(&source, b"original").unwrap();
    let before = hash(&source);
    let image = ImageF32 {
        w: 16,
        h: 16,
        channels: 4,
        data: (0..16 * 16)
            .flat_map(|p| {
                if p % 16 < 8 {
                    [0.2, 0.1, 0.35, 0.0]
                } else {
                    [0.3, 0.4, 0.4, 0.0]
                }
            })
            .collect(),
    };
    let cancelled = AtomicBool::new(false);
    let custom = folder.path().join("custom.icc");
    fs::write(&custom, lx_cms::Profile::srgb().rgb_bytes().unwrap()).unwrap();
    let mut settings = Settings {
        size: Size::Percent(75.0),
        ..Settings::default()
    };
    for profile in [
        OutputProfile::Srgb,
        OutputProfile::DisplayP3,
        OutputProfile::AdobeRgb,
        OutputProfile::Rec2020,
        OutputProfile::ProPhoto,
        OutputProfile::Custom(custom),
    ] {
        settings.profile = profile;
        let (plain, icc) =
            finish_linear_rec2020(image.clone(), &settings, None, &cancelled).unwrap();
        assert_eq!((plain.w, plain.h, plain.data.len()), (12, 12, 12 * 12 * 4));
        assert!(plain.data.iter().all(|v| v.is_finite()));
        assert_eq!(
            lx_cms::Profile::from_bytes(&icc)
                .unwrap()
                .rgb_bytes()
                .unwrap(),
            icc
        );
        settings.sharpening = Some((Medium::Screen, Strength::High));
        let (sharp, _) = finish_linear_rec2020(image.clone(), &settings, None, &cancelled).unwrap();
        assert_ne!(plain.data, sharp.data);
        settings.sharpening = None;
    }
    assert_eq!(before, hash(&source));
}

/// The strips are compressed in parallel. They must be the bytes that the TIFF
/// crate writes when it compresses them one after the other.
#[test]
fn tiff_strips_match_the_serial_encoder() {
    let _quiet = crate::heavy_test();
    use tiff::encoder::{Compression, DeflateLevel, TiffEncoder, colortype};
    fn strips(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut decoder = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)).unwrap();
        let mut list = |tag| decoder.get_tag_u32_vec(tag).unwrap();
        let (offsets, lengths) = (list(tiff::tags::Tag::StripOffsets), list(tiff::tags::Tag::StripByteCounts));
        offsets.iter().zip(&lengths).map(|(&at, &len)| bytes[at as usize..(at + len) as usize].to_vec()).collect()
    }
    let folder = scratch();
    let source = folder.path().join("strips.nef");
    fs::write(&source, b"original").unwrap();
    let icc = lx_cms::Profile::darktable_srgb_output().rgb_bytes().unwrap();
    let image = sample_image(3001, 401);
    for depth in [TiffDepth::Eight, TiffDepth::Sixteen, TiffDepth::Float] {
        for (compression, reference) in [
            (TiffCompression::None, Compression::Uncompressed),
            (TiffCompression::Deflate, Compression::Deflate(DeflateLevel::Balanced)),
            (TiffCompression::Lzw, Compression::Lzw),
        ] {
            let settings = Settings {
                destination: folder.path().into(),
                format: Format::Tiff { depth, compression },
                metadata: MetadataMode::None,
                filename: format!("{depth:?}-{compression:?}"),
                ..Settings::default()
            };
            let output = publish(&image, &icc, &settings, &Metadata::default(), &source, 1, &AtomicBool::new(false)).unwrap();
            let written = fs::read(&output).unwrap();
            // The pixels as written, so that this compares only the encoding.
            let mut decoder = tiff::decoder::Decoder::new(std::io::Cursor::new(&written)).unwrap();
            let rows = decoder.get_tag_u32(tiff::tags::Tag::RowsPerStrip).unwrap();
            let pixels = decoder.read_image().unwrap();
            let mut serial = std::io::Cursor::new(Vec::new());
            let mut encoder = TiffEncoder::new(&mut serial).unwrap().with_compression(reference);
            if matches!(reference, Compression::Deflate(_)) && !matches!(depth, TiffDepth::Float) {
                encoder = encoder.with_predictor(tiff::tags::Predictor::Horizontal);
            }
            macro_rules! encode {
                ($color:ty, $pixels:expr) => {{
                    let mut tiff = encoder.new_image::<$color>(image.w, image.h).unwrap();
                    tiff.rows_per_strip(rows).unwrap();
                    tiff.write_data($pixels).unwrap();
                }};
            }
            match &pixels {
                tiff::decoder::DecodingResult::U8(data) => encode!(colortype::RGB8, data),
                tiff::decoder::DecodingResult::U16(data) => encode!(colortype::RGB16, data),
                tiff::decoder::DecodingResult::F32(data) => encode!(colortype::RGB32Float, data),
                _ => panic!("unexpected sample type"),
            }
            let (parallel, serial) = (strips(&written), strips(serial.get_ref()));
            assert!(parallel.len() > 1, "{depth:?} {compression:?}: one strip only");
            assert!(parallel == serial, "{depth:?} {compression:?}: strips differ");
        }
    }
}
