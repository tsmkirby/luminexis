use lx_libraw::processing::{
    bilinear_bayer, fuji_rotate, green_matching, median_filter, ppg_bayer, pre_interpolate_bayer,
    scale_colors_samples, stretch, BayerCfa, BayerPreparation,
};
use lx_libraw::raw2image::Image;
use std::io::{BufWriter, Write};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [test, output, _workers]: [String; 3] = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected CASE OUTPUT WORKERS")?;
    let test: u32 = test.parse()?;
    let (active_width, active_height) = (123usize, 101usize);
    let shrink = matches!(test, 2 | 3 | 17);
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
                    if (15..=17).contains(&test) {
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
    let start = Instant::now();
    match test {
        0..=3 | 18..=20 => {
            mix_green = pre_interpolate_bayer(
                &mut image,
                &mut cfa,
                BayerPreparation {
                    active_width,
                    active_height,
                    shrink,
                    half_size: test == 3,
                    four_color_rgb: test == 1,
                },
            )?;
            if test >= 19 {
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
    out.flush()?;
    Ok(())
}
