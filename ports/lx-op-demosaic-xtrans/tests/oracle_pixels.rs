use lx_op_demosaic_xtrans::{
    fdc_hybrid, fdc_pure, markesteijn_1pass, markesteijn_3pass, markesteijn_3pass_dual,
    mask_preview_box3, monochrome, photosite_color, vng, DualOptions, XTrans,
};
use std::{fs, path::PathBuf};
const CASES: [(&str, usize, usize, usize, usize); 7] = [
    ("flat", 36, 36, 0, 0),
    ("gradient", 43, 37, 1, 2),
    ("edge", 37, 42, 2, 1),
    ("clipped", 48, 41, 4, 5),
    ("seam", 121, 113, 5, 3),
    ("xt5", 128, 128, 1, 1),
    ("multi", 219, 233, 3, 4),
];
const PATTERN: XTrans = [
    [1, 2, 1, 1, 0, 1],
    [0, 1, 0, 2, 1, 2],
    [1, 2, 1, 1, 0, 1],
    [1, 0, 1, 1, 2, 1],
    [2, 1, 2, 0, 1, 0],
    [1, 0, 1, 1, 2, 1],
];
const EXTREME: (&str, usize, usize, usize, usize) = ("extreme", 141, 127, 1, 4);
fn load(name: &str, ext: &str) -> Vec<f32> {
    let path = std::env::var_os("LX_XTRANS_FIXTURE_ROOT").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"))
        .join("cref/fixtures")
        .join(format!("{name}.{ext}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; generate the oracle fixtures using the commands in docs/tasks/P4-75-result.md",
            path.display()
        )
    });
    assert_eq!(bytes.len() % 4, 0);
    bytes
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
        .collect()
}
#[test]
fn shipped_pixels_are_bit_exact() {
    compare_with_shipped("out", 12, markesteijn_1pass, None);
}

#[test]
fn markesteijn_3pass_shipped_pixels_are_bit_exact() {
    compare_with_shipped("markesteijn-3", 17, markesteijn_3pass, Some(EXTREME));
}

#[test]
fn vng_shipped_pixels_are_bit_exact() {
    compare_with_shipped("vng", 2, vng, Some(EXTREME));
}

#[test]
fn fdc_hybrid_shipped_pixels_are_bit_exact() {
    compare_with_shipped("fdc-hybrid", 13, fdc_hybrid, Some(EXTREME));
}

#[test]
fn fdc_pure_shipped_pixels_are_bit_exact() {
    compare_with_shipped("fdc-pure", 13, fdc_pure, Some(EXTREME));
}

#[test]
fn passthrough_shipped_pixels_are_bit_exact() {
    compare_with_shipped("monochrome", 0, monochrome, Some(EXTREME));
    compare_with_shipped("photosite", 0, photosite_color, Some(EXTREME));
    compare_with_shipped("box3", 1, mask_preview_box3, Some(EXTREME));
}

#[test]
fn dual_blend_shipped_pixels_are_bit_exact() {
    compare_with_shipped(
        "dual",
        17,
        |o, i, w, h, p| markesteijn_3pass_dual(o, i, w, h, p, DualOptions::default()),
        Some(EXTREME),
    );
}

#[test]
fn dual_mask_shipped_pixels_are_bit_exact() {
    compare_with_shipped(
        "dual-mask",
        17,
        |o, i, w, h, p| {
            markesteijn_3pass_dual(
                o,
                i,
                w,
                h,
                p,
                DualOptions {
                    white_balance: Some([2.2, 1.0, 1.6]),
                    show_mask: true,
                    ..DualOptions::default()
                },
            )
        },
        Some(EXTREME),
    );
}

fn compare_with_shipped(
    output_suffix: &str,
    pad: usize,
    demosaic: fn(&mut [f32], &[f32], usize, usize, &XTrans),
    extra_case: Option<(&str, usize, usize, usize, usize)>,
) {
    let mut total_bad = 0;
    let mut cases: Vec<_> = CASES
        .into_iter()
        .map(|(name, w, h, dy, dx)| (name.to_owned(), w, h, dy, dx))
        .collect();
    for dy in 0..6 {
        for dx in 0..6 {
            cases.push((format!("phase-{dy}-{dx}"), 43, 37, dy, dx));
        }
    }
    if let Some((name, w, h, dy, dx)) = extra_case {
        cases.push((name.to_owned(), w, h, dy, dx));
    }
    for (name, w, h, dy, dx) in cases {
        let pattern =
            std::array::from_fn(|y| std::array::from_fn(|x| PATTERN[(y + dy) % 6][(x + dx) % 6]));
        let input = load(&name, "in");
        let want = load(&name, output_suffix);
        let mut got = vec![0.; w * h * 4];
        demosaic(&mut got, &input, w, h, &pattern);
        assert_eq!(got.len(), want.len());
        let mut first = None;
        let (mut border, mut interior, mut sampled) = (0, 0, 0);
        for (i, (a, b)) in got.iter().zip(&want).enumerate() {
            if a.to_bits() == b.to_bits() {
                continue;
            }
            let (y, x, c) = (i / 4 / w, i / 4 % w, i % 4);
            first.get_or_insert((y, x, c, a.to_bits(), b.to_bits(), *a, *b));
            if y < pad || x < pad || y >= h - pad || x >= w - pad {
                border += 1;
            } else {
                interior += 1;
            }
            if c == pattern[y % 6][x % 6] as usize {
                sampled += 1;
            }
        }
        println!(
            "{name}: border={border}, interior={interior}, sampled={sampled}, first={first:?}"
        );
        total_bad += border + interior;
    }
    assert_eq!(total_bad, 0, "shipped-object comparison at tolerance zero");
}
