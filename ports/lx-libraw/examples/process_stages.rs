use lx_libraw::processing::{
    ahd_bayer, bilinear_bayer, convert_to_rgb, fuji_rotate, green_matching, median_filter,
    ppg_bayer, pre_interpolate_bayer, process_highlights, scale_colors_samples, stretch, vng_bayer,
    wavelet_denoise, BayerCfa, BayerPreparation, WaveletLevels,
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
    let (active_width, active_height) = if test == 44 {
        (163, 145)
    } else if test == 45 {
        (64, 67)
    } else if test == 47 {
        (529, 523)
    } else if test == 48 {
        (10, 9)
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
    let mut mix_green = false;
    let mut histogram = None;
    let mut wavelet_levels = None;
    let mut raw_color = false;
    let start = Instant::now();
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
        46..=48 => {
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
            ahd_bayer(
                &mut image,
                cfa,
                [
                    [1.37, -0.235, -0.107, 0.13],
                    [-0.11, 1.67, -0.43, -0.02],
                    [0.105, -0.52, 1.28, 0.095],
                ],
                workers,
            )?;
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
