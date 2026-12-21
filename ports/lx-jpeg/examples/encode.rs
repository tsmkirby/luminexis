//! Command-line adapter for the DLL encoder oracle.
use std::{error::Error, fs, time::Instant};

use lx_jpeg::{
    encode, encode_lossless, scale_quantization_table, ArithmeticConditioning, ColorSpace,
    DctMethod, EncodeOptions, JfifHeader, LosslessSettings, Marker, Progression, RestartInterval,
    Scan,
};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, width, height, input_color, jpeg_color, quality, baseline, sampling, restart, optimize, dct, custom, icc, repeats, smoothing] =
        args.as_slice()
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
    let (width, height) = (width.parse()?, height.parse()?);
    let input_color = colors[input_color.parse::<usize>()?];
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
    let mut options = EncodeOptions {
        quality: quality.parse()?,
        force_baseline: baseline == "1",
        arithmetic: match mode {
            4..=6 => Some(ArithmeticConditioning::default()),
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
            3 | 6 | 9 => Progression::Custom(&script),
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
    let repeats = repeats.parse::<u32>()?;
    let lossless = (mode >= 1000).then_some(LosslessSettings {
        precision: (mode / 1000) as u8,
        predictor: (mode / 100 % 10) as u8,
        point_transform: (mode % 100) as u8,
    });
    let words = lossless.filter(|settings| settings.precision > 8).map(|_| {
        pixels
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>()
    });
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
            (None, _) => encode(&pixels, width, height, input_color, &options)?,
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
