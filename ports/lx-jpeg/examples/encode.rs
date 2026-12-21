//! Command-line adapter for the DLL encoder oracle.
use std::{error::Error, fs, time::Instant};

use lx_jpeg::{
    encode, encode_12, encode_abbreviated, encode_abbreviated_12, encode_lossless, encode_raw,
    encode_raw_12, encode_tables, scale_quantization_table,
    ArithmeticConditioning, ColorSpace, DctMethod, EncodeOptions, HuffmanTable, HuffmanTables, JfifHeader, LosslessSettings,
    Marker, Progression, RawEncodePlane, RawEncoder, RestartInterval, Scan, ScanlineEncoder, ScanlineEncoding,
};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (raw_imcu, args) = if args.first().is_some_and(|arg| arg == "raw-imcu") {
        (true, &args[1..])
    } else {
        (false, args.as_slice())
    };
    let (scanline_input, args) = if args.first().is_some_and(|arg| arg == "scanlines") {
        (true, &args[1..])
    } else {
        (false, args)
    };
    let (action, args) = match args.split_first() {
        Some((action, rest)) if matches!(action.as_str(), "tables" | "abbreviated") => {
            (action.as_str(), rest)
        }
        _ => ("encode", args),
    };
    let [input, output, width, height, input_color, jpeg_color, quality, baseline, sampling, restart, optimize, dct, custom, icc, repeats, smoothing] =
        args
    else {
        return Err("expected INPUT OUTPUT WIDTH HEIGHT IN_COLOR JPEG_COLOR QUALITY FORCE_BASELINE SAMPLING RESTART MODE DCT CUSTOM_SCALE ICC_SIZE REPEATS SMOOTHING".into());
    };
    let colors = [
        ColorSpace::Default,
        ColorSpace::Gray,
        ColorSpace::Rgb,
        ColorSpace::YCbCr,
        ColorSpace::Cmyk,
        ColorSpace::Ycck,
        ColorSpace::ExtRgb,
        ColorSpace::Rgbx,
        ColorSpace::Bgr,
        ColorSpace::Bgrx,
        ColorSpace::Xbgr,
        ColorSpace::Xrgb,
        ColorSpace::Rgba,
        ColorSpace::Bgra,
        ColorSpace::Abgr,
        ColorSpace::Argb,
    ];
    let pixels = fs::read(input)?;
    let (width, height): (usize, usize) = (width.parse()?, height.parse()?);
    let input_index: usize = input_color.parse()?;
    let input_color = colors[input_index];
    let jpeg_color = colors[jpeg_color.parse::<usize>()?];
    let icc: Vec<_> = (0..icc.parse::<usize>()?)
        .map(|i| (i * 37 + i / 7) as u8)
        .collect();
    let markers = [
        Marker {
            code: 0xe1,
            payload: b"Exif\0\0test",
        },
        Marker {
            code: 0xfe,
            payload: b"test comment",
        },
    ];
    let indices = [0, 1, 2, 3];
    let count = match jpeg_color {
        ColorSpace::Gray => 1,
        ColorSpace::Cmyk | ColorSpace::Ycck => 4,
        _ => 3,
    };
    let mut script = Vec::new();
    for component in indices[..count].as_chunks::<1>().0 {
        for (start, end, high, low) in [(0, 0, 0, 1), (1, 17, 0, 0), (18, 63, 0, 0), (0, 0, 1, 0)] {
            script.push(Scan {
                components: component,
                start,
                end,
                high,
                low,
            });
        }
    }
    let mode = optimize.parse::<u16>()?;
    let custom_huffman = (80..=115).contains(&mode);
    let mode = if custom_huffman { mode - 80 } else { mode };
    let raw = (40..76).contains(&mode);
    let mode = if raw { mode - 40 } else { mode };
    let lossy12 = (20..36).contains(&mode);
    let mode = if lossy12 { mode - 20 } else { mode };
    if (10..=15).contains(&mode) {
        script.clear();
        let split = if mode < 12 {
            1
        } else {
            count.saturating_sub(1).max(1)
        };
        for components in [&indices[split..count], &indices[..split]] {
            if !components.is_empty() {
                script.push(Scan {
                    components,
                    start: 0,
                    end: 63,
                    high: 0,
                    low: 0,
                });
            }
        }
    }
    let mut options = EncodeOptions {
        quality: quality.parse()?,
        force_baseline: baseline == "1",
        arithmetic: match mode {
            4..=6 | 14..=15 => Some(ArithmeticConditioning::default()),
            7..=9 => Some(ArithmeticConditioning {
                dc: [[1, 3], [2, 4]],
                ac: [3, 12],
            }),
            _ => None,
        },
        jpeg_color,
        dct_method: [DctMethod::Islow, DctMethod::Ifast, DctMethod::Float][dct.parse::<usize>()?],
        optimize_huffman: mode % 2 != 0,
        progression: match mode {
            2 | 5 | 8 => Progression::DefaultScript,
            3 | 6 | 9 | 10..=15 => Progression::Custom(&script),
            _ => Progression::Sequential,
        },
        smoothing: smoothing.parse()?,
        restart: if let Some(rows) = restart.strip_prefix('-') {
            RestartInterval::Rows(rows.parse()?)
        } else {
            RestartInterval::Mcus(restart.parse()?)
        },
        ..EncodeOptions::default()
    };
    if sampling != "-" {
        let mut factors = [[1, 1]; 4];
        for (factor, pair) in factors
            .iter_mut()
            .zip(sampling.as_bytes().as_chunks::<2>().0)
        {
            *factor = pair.map(|x| x - b'0');
        }
        options.sampling = Some(factors);
    }
    let scale: i32 = custom.parse()?;
    if scale >= 0 {
        let base = std::array::from_fn(|i| ((i * 37 + 7) % 231 + 1) as u16);
        options.quantization_tables[2] = Some(scale_quantization_table(
            &base,
            scale,
            options.force_baseline,
        ));
        options.quantization_selectors = Some(
            if matches!(jpeg_color, ColorSpace::YCbCr | ColorSpace::Ycck) {
                [2, 1, 1, 0]
            } else {
                [2, 0, 0, 0]
            },
        );
    }
    if !icc.is_empty() {
        options.icc_profile = &icc;
        options.markers = &markers;
        if matches!(jpeg_color, ColorSpace::Gray | ColorSpace::YCbCr) {
            options.jfif = Some(Some(JfifHeader {
                density_unit: 1,
                density: [300, 240],
                ..JfifHeader::default()
            }));
        }
    }
    if custom_huffman {
        let dc = std::array::from_fn::<_, 16, _>(|index| index as u8);
        let ac = std::array::from_fn::<_, 256, _>(|index| index as u8);
        let mut dc_reversed = dc;
        let mut ac_reversed = ac;
        dc_reversed.reverse();
        ac_reversed.reverse();
        let mut dc_counts = [0; 16];
        dc_counts[4] = 16;
        let mut ac_counts = [0; 16];
        ac_counts[7..9].copy_from_slice(&[1, 255]);
        let tables = HuffmanTables {
            dc: [None, None, Some(HuffmanTable { counts: dc_counts, symbols: &dc_reversed }),
                Some(HuffmanTable { counts: dc_counts, symbols: &dc })],
            ac: [None, None, Some(HuffmanTable { counts: ac_counts, symbols: &ac_reversed }),
                Some(HuffmanTable { counts: ac_counts, symbols: &ac })],
            selectors: Some([[2, 3], [3, 2], [3, 2], [2, 3]]),
        };
        let bytes = if action == "tables" {
            tables.encode_tables(&options)?
        } else if lossy12 {
            let words: Vec<_> = pixels.as_chunks::<2>().0.iter().copied()
                .map(u16::from_le_bytes).collect();
            tables.encode_12(&words, width, height, input_color, &options, action == "abbreviated")?
        } else {
            tables.encode(&pixels, width, height, input_color, &options, action == "abbreviated")?
        };
        fs::write(output, bytes)?;
        return Ok(());
    }
    if action == "tables" {
        fs::write(output, encode_tables(&options)?)?;
        return Ok(());
    }
    let repeats = repeats.parse::<u32>()?;
    let lossless = (mode >= 1000).then_some(LosslessSettings {
        precision: (mode / 1000) as u8,
        predictor: (mode / 100 % 10) as u8,
        point_transform: (mode % 100) as u8,
    });
    let words = (lossy12 || lossless.is_some_and(|settings| settings.precision > 8)).then(|| {
        pixels
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>()
    });
    if scanline_input {
        let encoding = match (lossless, lossy12) {
            (Some(settings), _) => ScanlineEncoding::Lossless(settings),
            (None, true) => ScanlineEncoding::Dct12,
            (None, false) => ScanlineEncoding::Dct8,
        };
        let metadata = std::mem::take(&mut options.markers);
        let mut encoder = ScanlineEncoder::start(width, height, input_color, encoding, &options)?;
        for marker in metadata {
            let middle = marker.payload.len() / 2;
            encoder.start_marker(marker.code, marker.payload.len())?;
            encoder.write_marker_bytes(&marker.payload[..middle])?;
            encoder.write_marker_bytes(&marker.payload[middle..])?;
        }
        let stride = width * [0, 1, 3, 3, 4, 4, 3, 4, 3, 4, 4, 4, 4, 4, 4, 4][input_index];
        if let Some(words) = &words {
            for rows in words.chunks(stride * 3) {
                let rows: Vec<_> = rows.chunks_exact(stride).collect();
                assert_eq!(encoder.write_word_scanlines(&rows)?, rows.len());
            }
        } else {
            for rows in pixels.chunks(stride * 3) {
                let rows: Vec<_> = rows.chunks_exact(stride).collect();
                assert_eq!(encoder.write_scanlines(&rows)?, rows.len());
            }
        }
        let filename = fs::File::create(output)?;
        let mut destination = encoder.finish_to(action == "abbreviated", filename)?;
        destination.flush()?;
        return Ok(());
    }
    if raw {
        let sampling = options
            .sampling
            .ok_or("raw oracle requires explicit sampling")?;
        let sampling = &sampling[..count];
        let max_h = sampling.iter().map(|f| usize::from(f[0])).max().unwrap();
        let max_v = sampling.iter().map(|f| usize::from(f[1])).max().unwrap();
        let layout = sampling.iter().map(|&[h, v]| {
            let stride = (width * usize::from(h)).div_ceil(max_h * 8) * 8 + 3;
            let rows = height.div_ceil(max_v * 8) * usize::from(v) * 8;
            (stride, stride * rows)
        });
        let encoded = if raw_imcu {
            let rows: Vec<_> = sampling.iter().map(|f| usize::from(f[1]) * 8).collect();
            if let Some(words) = &words {
                let mut encoder = RawEncoder::new_12(width, height, jpeg_color, &options)?;
                feed_raw(&mut encoder, &raw_planes(words, layout)?, &rows, height)?;
                encoder.finish()?
            } else {
                let mut encoder = RawEncoder::new(width, height, jpeg_color, &options)?;
                feed_raw(&mut encoder, &raw_planes(&pixels, layout)?, &rows, height)?;
                encoder.finish()?
            }
        } else if let Some(words) = &words {
            encode_raw_12(
                &raw_planes(words, layout)?,
                width,
                height,
                jpeg_color,
                &options,
            )?
        } else {
            encode_raw(
                &raw_planes(&pixels, layout)?,
                width,
                height,
                jpeg_color,
                &options,
            )?
        };
        fs::write(output, encoded)?;
        return Ok(());
    }
    let mut bytes = Vec::new();
    let start = Instant::now();
    for _ in 0..repeats {
        bytes = match (lossless, &words) {
            (Some(settings), Some(words)) => {
                encode_lossless(words, width, height, input_color, settings, &options)?
            }
            (Some(settings), None) => {
                encode_lossless(&pixels, width, height, input_color, settings, &options)?
            }
            (None, Some(words)) if action == "abbreviated" => {
                encode_abbreviated_12(words, width, height, input_color, &options)?
            }
            (None, None) if action == "abbreviated" => {
                encode_abbreviated(&pixels, width, height, input_color, &options)?
            }
            (None, Some(words)) => encode_12(words, width, height, input_color, &options)?,
            (None, None) => encode(&pixels, width, height, input_color, &options)?,
        };
    }
    let elapsed = start.elapsed();
    if repeats > 1 {
        println!(
            "{:.3} ms/encode ({} bytes)",
            elapsed.as_secs_f64() * 1000.0 / f64::from(repeats),
            bytes.len()
        );
    }
    #[cfg(feature = "stage-profile")]
    lx_jpeg::profile::report(repeats, elapsed);
    fs::write(output, bytes)?;
    Ok(())
}

fn raw_planes<T>(
    mut samples: &[T],
    layout: impl IntoIterator<Item = (usize, usize)>,
) -> Result<Vec<RawEncodePlane<'_, T>>, Box<dyn Error>> {
    let mut planes = Vec::new();
    for (stride, length) in layout {
        let (plane, remainder) = samples.split_at_checked(length).ok_or("short raw plane")?;
        planes.push(RawEncodePlane {
            samples: plane,
            stride,
        });
        samples = remainder;
    }
    if !samples.is_empty() {
        return Err("trailing raw plane samples".into());
    }
    Ok(planes)
}

fn feed_raw<T: Copy + Into<u16>>(
    encoder: &mut RawEncoder<'_, T>,
    planes: &[RawEncodePlane<'_, T>],
    rows: &[usize],
    height: usize,
) -> Result<(), Box<dyn Error>> {
    let step = encoder.lines_per_imcu();
    for (group, y) in (0..height).step_by(step).enumerate() {
        assert_eq!(encoder.next_scanline(), y);
        assert!(encoder.write_imcu(&[]).is_err());
        assert_eq!(encoder.next_scanline(), y);
        let input: Vec<_> = planes.iter().zip(rows).map(|(plane, &rows)| {
            let start = group * rows * plane.stride;
            RawEncodePlane {
                samples: &plane.samples[start..start + rows * plane.stride],
                stride: plane.stride,
            }
        }).collect();
        assert_eq!(encoder.write_imcu(&input)?, step);
    }
    assert_eq!(encoder.write_imcu(&[])?, 0);
    Ok(())
}