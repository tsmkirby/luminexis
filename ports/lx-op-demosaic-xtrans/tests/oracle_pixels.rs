use lx_op_demosaic_xtrans::{markesteijn_1pass, XTrans};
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
fn load(name: &str, ext: &str) -> Vec<f32> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/cref/fixtures")
        .join(format!("{name}.{ext}.f32"));
    let bytes = fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; run cref/build_shipped.py and cref/fixtures.py",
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
    for (name, w, h, dy, dx) in cases {
        let pattern =
            std::array::from_fn(|y| std::array::from_fn(|x| PATTERN[(y + dy) % 6][(x + dx) % 6]));
        let input = load(&name, "in");
        let want = load(&name, "out");
        let mut got = vec![0.; w * h * 4];
        markesteijn_1pass(&mut got, &input, w, h, &pattern);
        assert_eq!(got.len(), want.len());
        let mut first = None;
        let (mut border, mut interior, mut sampled) = (0, 0, 0);
        for (i, (a, b)) in got.iter().zip(&want).enumerate() {
            if a.to_bits() == b.to_bits() {
                continue;
            }
            let (y, x, c) = (i / 4 / w, i / 4 % w, i % 4);
            first.get_or_insert((y, x, c, a.to_bits(), b.to_bits(), *a, *b));
            if y < 12 || x < 12 || y >= h - 12 || x >= w - 12 {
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
