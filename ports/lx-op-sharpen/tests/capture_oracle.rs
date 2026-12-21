use lx_op_sharpen::capture::{self, Part, Radius, SharpenOptions, Threshold, WorkingImage};

fn image(w: usize, h: usize, mode: usize) -> WorkingImage {
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let grain = ((x * 139 + y * 73 + x * y * 19) % 113) as f32 / 112.0;
            let level = match mode {
                0 => {
                    if (x + y) % 7 == 1 {
                        1.2
                    } else {
                        grain * 0.3
                    }
                }
                1 => {
                    if x < 95 {
                        0.2 + grain * 0.0008
                    } else {
                        0.2 + grain * 0.3
                    }
                }
                _ => {
                    if x < w / 2 {
                        grain * 0.012 - 0.002
                    } else {
                        0.45 + grain * 0.3
                    }
                }
            };
            data.extend([level * 1.07, level, level * 0.86]);
        }
    }
    WorkingImage {
        width: w,
        height: h,
        data,
    }
}

fn capture_fixtures() -> Vec<Vec<u32>> {
    let default = SharpenOptions::default();
    let cases = [
        (3, 4, 2, default, None, f32::INFINITY, false),
        (
            67,
            71,
            0,
            SharpenOptions {
                contrast: Threshold::Fixed(0.21),
                ..default
            },
            Some(0.7),
            1.0,
            false,
        ),
        (174, 163, 1, default, Some(0.95), 0.8, false),
        (
            113,
            77,
            2,
            SharpenOptions {
                radius: Radius::Fixed(0.5),
                contrast: Threshold::Fixed(0.0),
                ..default
            },
            None,
            f32::INFINITY,
            false,
        ),
        (
            155,
            102,
            2,
            SharpenOptions {
                radius: Radius::Fixed(1.8),
                stop_early: false,
                part: Some(Part {
                    x0: 36,
                    y0: 12,
                    x1: 132,
                    y1: 49,
                }),
                ..default
            },
            None,
            0.75,
            true,
        ),
        (
            98,
            89,
            2,
            SharpenOptions {
                radius: Radius::Fixed(1.8),
                contrast: Threshold::Fixed(0.0),
                level_scale: 2.0,
                pixels_per_site: 1.5,
                ..default
            },
            None,
            1.0,
            false,
        ),
    ];
    cases
        .into_iter()
        .map(|(w, h, mode, options, measured, clip, guide)| {
            let mut frame = image(w, h, mode);
            let guide = guide.then(|| image(w, h, 1));
            let (stats, mask) =
                capture::sharpen_with_mask(&mut frame, guide.as_ref(), &options, measured, clip);
            frame
                .data
                .into_iter()
                .chain(mask)
                .chain([
                    stats.radius,
                    stats.threshold,
                    stats.blend_mean,
                    stats.clipped,
                ])
                .map(f32::to_bits)
                .collect()
        })
        .collect()
}

fn checksum(bits: &[u32]) -> u64 {
    bits.iter()
        .flat_map(|b| b.to_le_bytes())
        .fold(0xcbf29ce484222325, |hash, b| {
            (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
}

#[test]
fn greycard_capture_oracle_and_worker_invariance() {
    fn run(workers: usize) -> Vec<Vec<u32>> {
        rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .unwrap()
            .install(capture_fixtures)
    }
    let single = run(1);
    assert_eq!(single, run(8));
    // The original GreyCard module produced these checksums from the same
    // synthetic fixtures, including every RGB sample, mask sample and statistic.
    let expected = [
        11450600875842407932,
        10885223441437078877,
        607076356857498611,
        13181715901325242053,
        15477485061673865222,
        10203697518407726231,
    ];
    assert_eq!(
        single.iter().map(|v| checksum(v)).collect::<Vec<_>>(),
        expected
    );
}
