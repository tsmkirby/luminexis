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
