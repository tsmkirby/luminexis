use lx_op_demosaic_xtrans::{
    fdc_hybrid, fdc_pure, markesteijn_1pass, markesteijn_3pass, markesteijn_3pass_dual,
    mask_preview_box3, monochrome, photosite_color, vng, DualOptions, XTrans,
};

#[test]
fn tile_rows_are_bit_identical_with_one_and_eight_threads() {
    const W: usize = 419;
    const H: usize = 567;
    const PATTERN: XTrans = [
        [1, 2, 1, 1, 0, 1],
        [0, 1, 0, 2, 1, 2],
        [1, 2, 1, 1, 0, 1],
        [1, 0, 1, 1, 2, 1],
        [2, 1, 2, 0, 1, 0],
        [1, 0, 1, 1, 2, 1],
    ];
    let input: Vec<f32> = (0..W * H)
        .map(|p| {
            let (y, x) = (p / W, p % W);
            let c = PATTERN[y % 6][x % 6] as f32;
            let mut v = (c + 1.0) / 16.0 + x as f32 / 2048.0 + y as f32 / 4096.0;
            if 2 * x > y + 13 {
                v += 0.5;
            }
            if (100..180).contains(&x) && (250..335).contains(&y) {
                v = 1.5;
            }
            v
        })
        .collect();
    type Demosaic = fn(&mut [f32], &[f32], usize, usize, &XTrans);
    for (demosaic, name, full_bands) in [
        (markesteijn_1pass as Demosaic, "Markesteijn 1-pass", 5),
        (markesteijn_3pass as Demosaic, "Markesteijn 3-pass", 6),
        (vng as Demosaic, "VNG", 17),
        (fdc_hybrid as Demosaic, "FDC hybrid", 5),
        (fdc_pure as Demosaic, "FDC pure", 5),
        (monochrome as Demosaic, "monochrome passthrough", H),
        (photosite_color as Demosaic, "color passthrough", H),
        (mask_preview_box3 as Demosaic, "box3 mask preview", H),
        (
            |o, i, w, h, p| markesteijn_3pass_dual(o, i, w, h, p, DualOptions::default()),
            "dual blend",
            6,
        ),
        (
            |o, i, w, h, p| {
                markesteijn_3pass_dual(
                    o,
                    i,
                    w,
                    h,
                    p,
                    DualOptions {
                        show_mask: true,
                        white_balance: Some([2.2, 1.0, 1.6]),
                        ..DualOptions::default()
                    },
                )
            },
            "dual mask",
            6,
        ),
    ] {
        let run = |threads: &str| {
            std::env::set_var("LX_THREADS", threads);
            let mut out = vec![0.0; W * H * 4];
            demosaic(&mut out, &input, W, H, &PATTERN);
            out
        };
        let parallel = run("8");
        let workers = lx_par::threads();
        assert!(workers > 1, "parallel test needs more than one worker");
        let serial = run("1");
        let again = run("8");
        let mismatches = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .filter(|(a, b)| a.to_bits() != b.to_bits())
                .count()
        };
        assert_eq!(mismatches(&parallel, &serial), 0);
        assert_eq!(mismatches(&parallel, &again), 0);
        if name == "monochrome passthrough" {
            assert!(parallel
                .chunks_exact(4)
                .zip(&input)
                .all(|(p, &v)| p == [v, v, v, 0.0]));
        } else {
            assert!(parallel.chunks_exact(4).filter(|p| p[0] != p[1]).count() > W * H / 10);
        }
        println!(
            "{name}: {} lanes identical with one and {workers} workers, including {full_bands} complete bands and partial tail",
            parallel.len()
        );
    }
}
