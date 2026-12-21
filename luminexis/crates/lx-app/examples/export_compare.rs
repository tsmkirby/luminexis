//! Compare two decoded RGB files without applying their ICC profiles.
use lx_app::export::Result;
use std::{fs::File, io::BufReader, path::Path};
use tiff::decoder::DecodingResult;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.as_slice() == ["--self-test"] {
        return self_test();
    }
    if args.len() != 2 {
        return Err("Usage: export_compare <LUMINEXIS file> <darktable file>".into());
    }
    let (count, max) = compare(Path::new(&args[0]), Path::new(&args[1]))?;
    println!("Differing RGB samples: {count}. Maximum absolute error: {max}");
    if count != 0 {
        return Err("Pixel comparison failed".into());
    }
    Ok(())
}

enum Pixels {
    U8(Vec<u8>),
    U16(Vec<u16>),
    F32(Vec<f32>),
}

fn decode(path: &Path) -> Result<((u32, u32), Pixels)> {
    let reader = BufReader::new(File::open(path)?);
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => {
            use image::ImageDecoder;
            let decoder = image::codecs::jpeg::JpegDecoder::new(reader)?;
            if decoder.color_type() != image::ColorType::Rgb8 {
                return Err("Expected RGB JPEG".into());
            }
            let dims = decoder.dimensions();
            let mut pixels = vec![0; decoder.total_bytes().try_into()?];
            decoder.read_image(&mut pixels)?;
            Ok((dims, Pixels::U8(pixels)))
        }
        "png" => {
            let mut decoder = png::Decoder::new_with_limits(reader, png::Limits { bytes: 2 << 30 })
                .read_info()?;
            let mut pixels = vec![0; decoder.output_buffer_size()];
            let frame = decoder.next_frame(&mut pixels)?;
            if frame.color_type != png::ColorType::Rgb {
                return Err("Expected RGB PNG".into());
            }
            pixels.truncate(frame.buffer_size());
            let samples = match frame.bit_depth {
                png::BitDepth::Eight => Pixels::U8(pixels),
                png::BitDepth::Sixteen => Pixels::U16(
                    pixels
                        .chunks_exact(2)
                        .map(|p| u16::from_be_bytes([p[0], p[1]]))
                        .collect(),
                ),
                _ => return Err("Expected 8-bit or 16-bit PNG".into()),
            };
            Ok(((frame.width, frame.height), samples))
        }
        "tif" | "tiff" => {
            let mut limits = tiff::decoder::Limits::default();
            limits.decoding_buffer_size = 2 << 30;
            let mut decoder = tiff::decoder::Decoder::new(reader)?.with_limits(limits);
            let dims = decoder.dimensions()?;
            if !matches!(decoder.colortype()?, tiff::ColorType::RGB(_)) {
                return Err("Expected RGB TIFF".into());
            }
            let samples = match decoder.read_image()? {
                DecodingResult::U8(p) => Pixels::U8(p),
                DecodingResult::U16(p) => Pixels::U16(p),
                DecodingResult::F32(p) => Pixels::F32(p),
                _ => return Err("Expected integer 8/16-bit or float 32-bit TIFF".into()),
            };
            Ok((dims, samples))
        }
        _ => Err(format!("Unsupported comparison format: {}", path.display()).into()),
    }
}

fn differences<T>(
    a: Vec<T>,
    b: Vec<T>,
    mut error: impl FnMut(T, T) -> Option<f64>,
) -> (usize, f64) {
    a.into_iter()
        .zip(b)
        .filter_map(|(a, b)| error(a, b))
        .fold((0, 0.0), |(count, max), error| (count + 1, max.max(error)))
}

fn compare(a: &Path, b: &Path) -> Result<(usize, f64)> {
    let (dims_a, a) = decode(a)?;
    let (dims_b, b) = decode(b)?;
    if dims_a != dims_b {
        return Err(format!("Dimensions differ: {dims_a:?} and {dims_b:?}").into());
    }
    Ok(match (a, b) {
        (Pixels::U8(a), Pixels::U8(b)) => {
            differences(a, b, |a, b| (a != b).then(|| f64::from(a.abs_diff(b))))
        }
        (Pixels::U16(a), Pixels::U16(b)) => {
            differences(a, b, |a, b| (a != b).then(|| f64::from(a.abs_diff(b))))
        }
        (Pixels::F32(a), Pixels::F32(b)) => differences(a, b, |a, b| {
            (a.to_bits() != b.to_bits()).then(|| {
                if a.is_finite() && b.is_finite() {
                    (f64::from(a) - f64::from(b)).abs()
                } else {
                    f64::INFINITY
                }
            })
        }),
        _ => return Err("Sample types differ".into()),
    })
}

fn self_test() -> Result<()> {
    use lx_app::export::{Format, Metadata, Settings, TiffCompression, TiffDepth, publish};
    use lx_core::ImageF32;
    use sha2::{Digest, Sha256};
    use std::{fs, sync::atomic::AtomicBool};

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p607-test");
    fs::create_dir_all(&root)?;
    let scratch = tempfile::tempdir_in(root)?;
    let source = scratch.path().join("original.nef");
    fs::write(&source, b"original")?;
    let original = Sha256::digest(fs::read(&source)?);
    let mut settings = Settings {
        destination: scratch.path().into(),
        ..Settings::default()
    };
    let icc = lx_cms::Profile::darktable_srgb_output().rgb_bytes()?;
    let a = ImageF32 {
        w: 16,
        h: 16,
        channels: 4,
        data: [0.0, 0.5, 1.0, 0.0].repeat(256),
    };
    let b = ImageF32 {
        data: [-0.0, 0.2, 1.0, 0.0].repeat(256),
        ..a.clone()
    };
    for format in [
        Format::Jpeg {
            quality: 95,
            subsampling: Default::default(),
        },
        Format::Png { sixteen_bit: false },
        Format::Png { sixteen_bit: true },
        Format::Tiff {
            depth: TiffDepth::Float,
            compression: TiffCompression::None,
        },
    ] {
        settings.format = format;
        let encode = |image| {
            publish(
                image,
                &icc,
                &settings,
                &Metadata::default(),
                &source,
                1,
                &AtomicBool::new(false),
            )
        };
        let a = encode(&a)?;
        let b = encode(&b)?;
        assert_eq!(compare(&a, &a)?, (0, 0.0));
        let (count, _) = compare(&a, &b)?;
        assert!(count >= 256);
        if matches!(format, Format::Tiff { .. }) {
            assert_eq!(count, 512);
        }
        assert_eq!(Sha256::digest(fs::read(&source)?), original);
    }
    assert!(!source.with_extension("nef.xmp").exists());
    println!("Comparator self-test passed for decoded JPEG, PNG 8/16 and TIFF float");
    Ok(())
}
