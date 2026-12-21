use lx_libraw::output::{
    copy_mem_image, dcraw_make_mem_image, dcraw_make_mem_thumb, dcraw_ppm_tiff_writer,
    dcraw_thumb_writer, ExportMetadata, ImageFile, ImageKind, OutputOptions,
};
use lx_libraw::processing::{
    aahd_bayer, ahd_bayer, bilinear_bayer, convert_to_rgb, dcb_bayer, dcb_bayer_enhanced,
    dht_bayer, fuji_rotate, green_matching, median_filter, ppg_bayer, pre_interpolate_bayer,
    process_highlights, scale_colors_samples, stretch, vng_bayer, wavelet_denoise, BayerCfa,
    BayerPreparation, WaveletLevels,
};
use lx_libraw::raw2image::Image;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [test, output, workers]: [String; 3] = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected CASE OUTPUT WORKERS")?;
    let test: u32 = test.parse()?;
    let workers: usize = workers.parse()?;
    if (91..=96).contains(&test) {
        return dump_bayer_buffer(test as usize - 91, &output);
    }
    let (active_width, active_height) = if test == 44 {
        (163, 145)
    } else if test == 45 {
        (64, 67)
    } else if test == 47 {
        (529, 523)
    } else if test == 48 {
        (10, 9)
    } else if test == 82 {
        (259, 81)
    } else {
        (123usize, 101usize)
    };
    let shrink = matches!(test, 2 | 3 | 17 | 23 | 27 | 44);
    let shift = usize::from(shrink);
    let width = active_width.div_ceil(1 << shift);
    let height = active_height.div_ceil(1 << shift);
    let mut random = 91u32;
    let mut image = Image {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| {
                std::array::from_fn(|c| {
                    random = random.wrapping_mul(1664525).wrapping_add(1013904223);
                    let value = (random >> 16) as u16;
                    if (26..=28).contains(&test) {
                        let seed = test != 28 && ((i / width / 8 + i % width / 8) % 6 == 0);
                        if c == 2 {
                            if seed {
                                31000
                            } else {
                                65000 - value % 500
                            }
                        } else if seed {
                            [27000, 20000, 0, 24500][c] + value % 100
                        } else {
                            55000 + value % 10000
                        }
                    } else if (15..=17).contains(&test) {
                        if i % 199 == 0 {
                            65535
                        } else {
                            1000 + 80 * c as u16 + value % 59
                        }
                    } else if matches!(test, 76 | 77 | 80 | 81) {
                        if i % 199 == 0 {
                            value
                        } else {
                            64 + c as u16 * 7 + value % 31
                        }
                    } else if i % 199 == 0 && test >= 12 {
                        0
                    } else {
                        value
                    }
                })
            })
            .collect(),
    };
    let mut cfa = BayerCfa {
        filters: if test % 2 == 1 {
            0x1e1e1e1e
        } else {
            0xb4b4b4b4
        },
        colors: 3,
    };
    if matches!(test, 50..=52 | 73..=82) {
        for (i, pixel) in image.pixels.iter_mut().enumerate() {
            let shift = (((i / width) & 7) * 2 + ((i % width) & 1)) * 2;
            let measured = pixel[((cfa.filters >> shift) & 3) as usize];
            *pixel = [0; 4];
            pixel[((cfa.filters >> shift) & 3) as usize] = measured;
        }
    }
    let mut mix_green = false;
    let mut histogram = None;
    let mut wavelet_levels = None;
    let mut raw_color = false;
    let start = Instant::now();
    if matches!(test, 53..=72 | 83..=90) {
        export_test(test, &output, image)?;
        println!("{:.9}", start.elapsed().as_secs_f64());
        return Ok(());
    }
    match test {
        0..=3 | 18..=23 => {
            mix_green = pre_interpolate_bayer(
                &mut image,
                &mut cfa,
                BayerPreparation {
                    active_width,
                    active_height,
                    shrink,
                    half_size: matches!(test, 3 | 23),
                    four_color_rgb: matches!(test, 1 | 22),
                },
            )?;
            if test == 23 {
                lx_libraw::processing::mix_green(&mut image, &mut cfa.colors)?;
            } else if test >= 21 {
                vng_bayer(&mut image, cfa)?;
            } else if test >= 19 {
                ppg_bayer(&mut image, cfa)?;
            } else if cfa.filters != 0 && test != 18 {
                bilinear_bayer(&mut image, cfa)?;
            }
        }
        4 | 5 => median_filter(&mut image, (test - 3) as usize)?,
        6..=8 => stretch(&mut image, [0.7, 1.6, 1.0][(test - 6) as usize], cfa.colors)?,
        9..=11 => {
            cfa.colors = if test == 11 { 4 } else { 3 };
            fuji_rotate(
                &mut image,
                if test == 9 { 50 } else { 100 },
                test == 10,
                cfa.colors,
            )?;
        }
        12..=14 => {
            let black = if test == 12 { [0; 4] } else { [70, 79, 88, 97] };
            let levels = [0, 29, 58, 87, 116, 145];
            let pattern = (test == 14).then_some((3, 2, levels.as_slice()));
            scale_colors_samples(&mut image, [1.25, 0.7, 1.5, 0.93], black, pattern)?;
        }
        15..=17 => green_matching(&mut image, cfa, 65535, shrink, false)?,
        24..=29 => {
            cfa.colors = if matches!(test, 25 | 27) { 4 } else { 3 };
            let mode = [2, 2, 3, 6, 4, 1][(test - 24) as usize];
            process_highlights(&mut image, cfa.colors, [0.53, 0.41, 1., 0.61], mode, shrink)?;
        }
        30..=41 | 49 => {
            cfa.colors = if test == 49 {
                2
            } else if test == 39 {
                1
            } else if test.is_multiple_of(2) {
                4
            } else {
                3
            };
            cfa.filters = 0;
            raw_color = test == 40;
            let output_color = match test {
                38 => 0,
                39 | 40 | 49 => 1,
                41 => 9,
                _ => test as i32 - 29,
            };
            let matrix = [
                [1.37, -0.235, -0.107, 0.13],
                [-0.11, 1.67, -0.43, -0.02],
                [0.105, -0.52, 1.28, 0.095],
            ];
            histogram = Some(convert_to_rgb(
                &mut image,
                &mut cfa.colors,
                matrix,
                output_color,
                &mut raw_color,
            )?);
        }
        42..=45 => {
            if test == 43 {
                cfa.filters = 0;
                cfa.colors = 4;
            }
            let mut levels = WaveletLevels {
                maximum: if test == 43 { 65535 } else { 8191 },
                black: 23,
                channel_black: [17, 29, 31, 33],
            };
            let threshold = if test == 44 { 10000. } else { 120. };
            wavelet_denoise(
                &mut image,
                cfa,
                (active_width, active_height),
                shrink,
                threshold,
                [2.1, 1., 1.6, 1.07],
                &mut levels,
            )?;
            wavelet_levels = Some(levels);
        }
        46..=48 | 50..=52 | 73..=82 => {
            mix_green = pre_interpolate_bayer(
                &mut image,
                &mut cfa,
                BayerPreparation {
                    active_width,
                    active_height,
                    shrink: false,
                    half_size: false,
                    four_color_rgb: false,
                },
            )?;
            let matrix = [
                [1.37, -0.235, -0.107, 0.13],
                [-0.11, 1.67, -0.43, -0.02],
                [0.105, -0.52, 1.28, 0.095],
            ];
            match test {
                78..=81 => aahd_bayer(&mut image, cfa, matrix)?,
                74..=77 => dht_bayer(&mut image, cfa)?,
                73 => dcb_bayer_enhanced(&mut image, cfa, 2)?,
                50..=52 => dcb_bayer(&mut image, cfa, (test - 50) as usize)?,
                _ => ahd_bayer(&mut image, cfa, matrix, workers)?,
            }
        }
        _ => return Err("invalid case".into()),
    }
    println!("{:.9}", start.elapsed().as_secs_f64());
    let mut out = BufWriter::new(std::fs::File::create(output)?);
    for value in [
        image.width as u32,
        image.height as u32,
        cfa.filters,
        cfa.colors as u32,
        u32::from(mix_green),
    ] {
        out.write_all(&value.to_le_bytes())?;
    }
    for pixel in image.pixels {
        for sample in pixel {
            out.write_all(&sample.to_le_bytes())?;
        }
    }
    if let Some(histogram) = histogram {
        out.write_all(&u32::from(raw_color).to_le_bytes())?;
        for value in histogram.into_iter().flatten() {
            out.write_all(&value.to_le_bytes())?;
        }
    }
    if let Some(levels) = wavelet_levels {
        for value in [levels.maximum, levels.black]
            .into_iter()
            .chain(levels.channel_black)
        {
            out.write_all(&value.to_le_bytes())?;
        }
    }
    out.flush()?;
    Ok(())
}

fn dump_bayer_buffer(test: usize, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let begin = Instant::now();
    let width = if test == 2 { 30 } else { 32 };
    let height = 24;
    let margin = if test == 0 { 0 } else { 2 };
    let loader_flags = [0, 1, 0, 0, 0, 0x23][test];
    let stride = [32, 40, 40, 40, 48, 64][test];
    let modulus = if test == 5 { 32 } else { 256 };
    let bytes: Vec<_> = (0..stride * usize::from(height))
        .map(|i| ((i * 37 + 17) % modulus) as u8)
        .collect();
    let raw = BayerBuffer::open(
        &bytes,
        BayerBufferOptions {
            width,
            height,
            left_margin: margin,
            top_margin: margin,
            right_margin: margin,
            bottom_margin: margin,
            processing_flags: 22,
            bayer_pattern: 0x94,
            unused_bits: 1,
            loader_flags,
            black_level: 14,
        },
    )?;
    let g = raw.geometry;
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    for value in [
        u32::from(g.raw_width),
        u32::from(g.raw_height),
        u32::from(g.width),
        u32::from(g.height),
        u32::from(raw.flip),
        g.filters,
        raw.white_level,
        raw.black_level,
        raw.unpacked_white_level(),
    ] {
        out.write_all(&value.to_le_bytes())?;
    }
    for value in raw.unpack()? {
        out.write_all(&value.to_le_bytes())?;
    }
    out.flush()?;
    println!("{:.9}", begin.elapsed().as_secs_f64());
    Ok(())
}

fn export_test(test: u32, path: &str, mut image: Image) -> Result<(), Box<dyn std::error::Error>> {
    let options = OutputOptions {
        flip: ((test - 53) & 7) as u8,
        colors: if test == 61 {
            1
        } else if matches!(test, 62 | 85) {
            4
        } else {
            3
        },
        bits: if test % 2 == 1 { 8 } else { 16 },
        no_auto_bright: test.is_multiple_of(3),
        bright: if test % 2 == 1 { 1. } else { 0.8 },
        gamma: if test == 59 { [0., 3.] } else { [0.45, 4.5] },
        ..OutputOptions::default()
    };
    let mut gps = [0; 32];
    gps[0] = 41;
    gps[1] = 1;
    gps[29] = u32::from(b'N');
    gps[30] = u32::from(b'W');
    let metadata = ExportMetadata {
        description: "output probe",
        make: "LX",
        model: "Oracle Camera",
        artist: "Test Operator",
        shutter: 0.0125,
        aperture: 5.6,
        focal_length: 80.,
        iso: 400.,
        timestamp: 1234567890,
        local_date: b"2009:02:13 23:31:30",
        gps: (test == 71).then_some(&gps),
        ..ExportMetadata::default()
    };
    if (86..=90).contains(&test) {
        let kind = match test {
            86 | 87 => ImageKind::Bitmap,
            90 => ImageKind::JpegXl,
            _ => ImageKind::Jpeg,
        };
        let colors = if test == 86 { 1 } else { 3 };
        let length = 32 * usize::from(colors);
        let mut data = [21; 96];
        data[length - 1] = 0;
        if test == 88 {
            data[6..11].copy_from_slice(b"Exif\0");
        }
        let mut output = BufWriter::new(std::fs::File::create(path)?);
        dcraw_thumb_writer(
            &mut output,
            kind,
            &data[..length],
            (8, 4),
            colors,
            options.flip,
            &metadata,
        )?;
        return Ok(output.flush()?);
    }
    let mut histogram = std::array::from_fn(|_| vec![0; 8192]);
    for (i, pixel) in image.pixels.iter_mut().enumerate() {
        for c in 0..usize::from(options.colors) {
            if i % 7 == 0 {
                pixel[c] >>= 2;
            }
            histogram[c][usize::from(pixel[c] >> 3)] += 1;
        }
    }
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    if (83..=85).contains(&test) {
        let (width, height) = if options.flip & 4 == 0 {
            (image.width, image.height)
        } else {
            (image.height, image.width)
        };
        let pitch = width * usize::from(options.bits / 8) * usize::from(options.colors) + 14;
        let mut data = vec![0xa5; height * pitch];
        let stride = if test == 84 {
            -(pitch as isize)
        } else {
            pitch as isize
        };
        copy_mem_image(&image, &histogram, options, &mut data, stride, test != 85)?;
        out.write_all(&data)?;
        return Ok(out.flush()?);
    }
    if (61..=64).contains(&test) || test >= 70 {
        let format = if matches!(test, 63 | 64 | 71 | 72) {
            ImageFile::Tiff {
                icc_profile: if test >= 71 { b"\0\0\0\x08ICC\0" } else { &[] },
            }
        } else {
            ImageFile::Netpbm {
                include_metadata: test <= 62,
            }
        };
        dcraw_ppm_tiff_writer(&mut out, &image, &histogram, options, &metadata, format)?;
    } else {
        let memory = if test >= 65 {
            let kind = match test {
                65 => ImageKind::Bitmap,
                68 => ImageKind::H265,
                69 => ImageKind::JpegXl,
                _ => ImageKind::Jpeg,
            };
            let mut data = [21; 96];
            data[95] = 0;
            if test == 66 {
                data[6..11].copy_from_slice(b"Exif\0");
            }
            dcraw_make_mem_thumb(kind, &data, (8, 4), 3, options.flip, &metadata)?
        } else {
            dcraw_make_mem_image(&image, &histogram, options)?
        };
        let kind = match memory.kind {
            ImageKind::Jpeg => 1,
            ImageKind::Bitmap => 2,
            ImageKind::H265 => 4,
            ImageKind::JpegXl => 3,
        };
        for value in [
            kind,
            u32::from(memory.width),
            u32::from(memory.height),
            u32::from(memory.colors),
            u32::from(memory.bits),
            memory.data.len() as u32,
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        out.write_all(&memory.data)?;
    }
    out.flush()?;
    Ok(())
}
use lx_libraw::decoders::bayer_buffer::{BayerBuffer, BayerBufferOptions};
